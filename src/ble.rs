use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use btleplug::api::{
    Central, CharPropFlags, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType,
};
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures::StreamExt;
use tokio::time::{sleep, timeout, Instant};
use tracing::{info, warn};
use uuid::Uuid;

use crate::atvv::{self, Adpcm, Caps};
use crate::device;
use crate::state::Event;

const OUTPUT_RATE: u32 = 16_000;
const MAX_RECORD_DURATION: Duration = Duration::from_secs(30);
const CLOSE_GRACE: Duration = Duration::from_secs(1);
const MAX_RECORD_SAMPLES: usize = OUTPUT_RATE as usize * 30;

#[derive(Clone, Debug, serde::Serialize)]
pub struct ScanHit {
    pub name: String,
    pub id: String,
    pub rssi: i16,
}

pub async fn scan(seconds: u64) -> Result<Vec<ScanHit>> {
    let adapter = adapter().await?;
    adapter.start_scan(ScanFilter::default()).await?;
    sleep(Duration::from_secs(seconds)).await;
    let mut hits = Vec::new();
    for p in adapter.peripherals().await? {
        let props = p.properties().await?.unwrap_or_default();
        let name = props.local_name.unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        if device::name_looks_like_rc003(&name) || name.contains("小米") || name.contains("MI") {
            hits.push(ScanHit {
                name,
                id: p.id().to_string(),
                rssi: props.rssi.unwrap_or(0),
            });
        }
    }
    adapter.stop_scan().await.ok();
    hits.sort_by_key(|h| std::cmp::Reverse(h.rssi));
    Ok(hits)
}

pub async fn run_atvv(
    log: Arc<Mutex<Vec<String>>>,
    pcm_tx: SyncSender<(Vec<i16>, u32)>,
    event_tx: Sender<Event>,
    mic_rx: Receiver<bool>,
) {
    loop {
        if let Err(err) = atvv_session(&log, &pcm_tx, &event_tx, &mic_rx).await {
            push(&log, format!("ATVV: {err}"));
            warn!("ATVV: {err:#}");
            voice_status(&event_tx, "disconnected");
        }
        sleep(Duration::from_secs(3)).await;
    }
}

async fn adapter() -> Result<Adapter> {
    let manager = Manager::new().await?;
    manager
        .adapters()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("no bluetooth adapter"))
}

async fn find_remote(adapter: &Adapter) -> Result<Option<Peripheral>> {
    let service = Uuid::parse_str(atvv::SERVICE)?;
    for p in adapter.peripherals().await? {
        let props = match p.properties().await {
            Ok(props) => props.unwrap_or_default(),
            Err(err) => {
                warn!(id = %p.id(), "ATVV properties unavailable: {err}");
                continue;
            }
        };
        let by_name = props
            .local_name
            .as_deref()
            .is_some_and(device::name_looks_like_rc003);
        let by_advertised_service = props.services.contains(&service);
        let by_cached_service = p
            .characteristics()
            .iter()
            .any(|characteristic| characteristic.service_uuid == service);
        if by_name || by_advertised_service || by_cached_service {
            return Ok(Some(p));
        }
    }
    Ok(None)
}

async fn atvv_session(
    log: &Arc<Mutex<Vec<String>>>,
    pcm_tx: &SyncSender<(Vec<i16>, u32)>,
    event_tx: &Sender<Event>,
    mic_rx: &Receiver<bool>,
) -> Result<()> {
    let adapter = adapter().await?;
    let mut found = find_remote(&adapter).await?;
    let mut scanning = false;
    if found.is_none() {
        voice_status(event_tx, "scanning");
        adapter.start_scan(ScanFilter::default()).await?;
        scanning = true;
    }
    for _ in 0..25 {
        if found.is_some() {
            break;
        }
        sleep(Duration::from_millis(400)).await;
        found = find_remote(&adapter).await?;
    }
    if scanning {
        adapter.stop_scan().await.ok();
    }
    let peripheral = found.ok_or_else(|| anyhow::anyhow!("scan timeout"))?;
    let name = peripheral
        .properties()
        .await?
        .and_then(|p| p.local_name)
        .unwrap_or_else(|| "RC003".into());
    push(log, format!("ATVV connecting {name}"));
    voice_status(event_tx, "attaching");
    if !peripheral.is_connected().await? {
        peripheral.connect().await?;
    }
    peripheral.discover_services().await?;
    let tx_u = Uuid::parse_str(atvv::TX)?;
    let audio_u = Uuid::parse_str(atvv::AUDIO)?;
    let ctrl_u = Uuid::parse_str(atvv::CONTROL)?;
    let chars = peripheral.characteristics();
    let tx = find_char(&chars, tx_u).ok_or_else(|| anyhow::anyhow!("no TX char"))?;
    let audio = find_char(&chars, audio_u).ok_or_else(|| anyhow::anyhow!("no audio char"))?;
    let ctrl = find_char(&chars, ctrl_u).ok_or_else(|| anyhow::anyhow!("no control char"))?;
    let mut notifications = peripheral.notifications().await?;
    peripheral.subscribe(&audio).await?;
    peripheral.subscribe(&ctrl).await?;
    write(&peripheral, &tx, atvv::GET_CAPS).await?;
    push(log, "ATVV subscribed".into());
    voice_status(event_tx, "ready");

    let mut caps = Caps {
        version: 0x0100,
        codec_mask: 0x03,
        interaction: 0x03,
        codec: atvv::CODEC_16K,
        frame_size: 20,
        sample_rate: 16_000,
        legacy: false,
    };
    let mut decoder = Adpcm::default();
    let mut pcm = Vec::new();
    let mut pending = Vec::new();
    let mut pending_sync = None;
    let mut streaming = false;
    let mut stream_id = 0u8;
    let mut stream_started: Option<Instant> = None;
    let mut close_requested: Option<Instant> = None;
    loop {
        loop {
            match mic_rx.try_recv() {
                Ok(false) if streaming && close_requested.is_none() => {
                    write(&peripheral, &tx, &atvv::mic_close(stream_id)).await?;
                    close_requested = Some(Instant::now());
                    push(log, format!("ATVV mic release; closing stream={stream_id}"));
                }
                Ok(_) => {}
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }

        if streaming {
            let wall_clock_limit =
                stream_started.is_some_and(|started| started.elapsed() >= MAX_RECORD_DURATION);
            let sample_limit = pcm.len() >= MAX_RECORD_SAMPLES;
            if (wall_clock_limit || sample_limit) && close_requested.is_none() {
                pcm.truncate(MAX_RECORD_SAMPLES);
                write(&peripheral, &tx, &atvv::mic_close(stream_id)).await?;
                close_requested = Some(Instant::now());
                push(
                    log,
                    format!("record limit reached; closing stream={stream_id}"),
                );
            }
            if close_requested.is_some_and(|requested| requested.elapsed() >= CLOSE_GRACE) {
                streaming = false;
                stream_started = None;
                close_requested = None;
                pending.clear();
                push(
                    log,
                    format!("record stop without acknowledgement samples={}", pcm.len()),
                );
                deliver_clip(log, pcm_tx, event_tx, std::mem::take(&mut pcm));
            }
        }

        let n = match timeout(Duration::from_millis(100), notifications.next()).await {
            Err(_) => continue,
            Ok(Some(notification)) => notification,
            Ok(None) => break,
        };
        if n.uuid == ctrl_u {
            match n.value.first().copied() {
                Some(0x0B) => {
                    if let Some(c) = Caps::parse(&n.value) {
                        caps = c;
                        push(
                            log,
                            format!(
                                "ATVV caps v=0x{:04X} mask=0x{:02X} model={} frame={} codec={} {}Hz",
                                caps.version,
                                caps.codec_mask,
                                caps.interaction,
                                caps.frame_size,
                                caps.codec,
                                caps.sample_rate
                            ),
                        );
                    } else {
                        let raw = n
                            .value
                            .iter()
                            .take(24)
                            .map(|byte| format!("{byte:02X}"))
                            .collect::<String>();
                        push(
                            log,
                            format!("ATVV invalid caps len={} raw={raw}", n.value.len()),
                        );
                    }
                }
                Some(0x08) => {
                    let command = caps.mic_open();
                    write(&peripheral, &tx, &command).await?;
                    push(log, format!("ATVV mic open mode={}", command[1]));
                }
                Some(0x04) => {
                    let Some(start) = atvv::parse_audio_start(&n.value) else {
                        push(log, "ATVV malformed audio start".into());
                        continue;
                    };
                    if streaming {
                        push(log, "ATVV replaced an unfinished audio stream".into());
                    }
                    streaming = false;
                    stream_started = None;
                    close_requested = None;
                    pcm.clear();
                    pending.clear();
                    pending_sync = None;
                    if !caps.set_codec(start.codec) {
                        push(log, format!("ATVV unsupported codec={}", start.codec));
                        if let Err(err) =
                            write(&peripheral, &tx, &atvv::mic_close(start.stream_id)).await
                        {
                            warn!("ATVV close unsupported stream: {err:#}");
                        }
                        continue;
                    }
                    decoder = Adpcm::default();
                    stream_id = start.stream_id;
                    streaming = true;
                    stream_started = Some(Instant::now());
                    push(
                        log,
                        format!(
                            "record start reason={} stream={} codec={} {}Hz",
                            start.reason, stream_id, caps.codec, caps.sample_rate
                        ),
                    );
                    voice_status(event_tx, "recording");
                }
                Some(0x00) if streaming => {
                    streaming = false;
                    stream_started = None;
                    close_requested = None;
                    pending.clear();
                    let reason = n.value.get(1).copied().unwrap_or(0xFF);
                    push(
                        log,
                        format!("record stop reason={reason} samples={}", pcm.len()),
                    );
                    deliver_clip(log, pcm_tx, event_tx, std::mem::take(&mut pcm));
                }
                Some(0x0A) if n.value.len() >= 7 => {
                    if let Some(sync) = atvv::parse_audio_sync(&n.value) {
                        if caps.set_codec(sync.codec) {
                            pending_sync = Some((sync.predictor, sync.step_index));
                            pending.clear();
                            push(
                                log,
                                format!(
                                    "ATVV sync seq={} codec={} {}Hz",
                                    sync.sequence, caps.codec, caps.sample_rate
                                ),
                            );
                        }
                    }
                }
                Some(code) => push(log, format!("ATVV control 0x{code:02X}")),
                None => {}
            }
        } else if n.uuid == audio_u && streaming {
            pending.extend_from_slice(&n.value);
            while streaming && pending.len() >= caps.frame_size {
                let frame: Vec<u8> = pending.drain(..caps.frame_size).collect();
                let payload = if caps.legacy {
                    if frame.len() < 6 {
                        continue;
                    }
                    let predictor = i16::from_be_bytes([frame[3], frame[4]]) as i32;
                    decoder.reset(predictor, frame[5] as i32);
                    &frame[6..]
                } else {
                    if let Some((predictor, index)) = pending_sync.take() {
                        decoder.reset(predictor, index);
                    }
                    frame.as_slice()
                };
                let decoded = decoder.decode(payload);
                if caps.sample_rate == 8_000 {
                    pcm.extend(atvv::upsample_8k_to_16k(&decoded));
                } else {
                    pcm.extend(decoded);
                }
            }
        }
    }
    Err(anyhow::anyhow!("notification stream ended"))
}

fn deliver_clip(
    log: &Arc<Mutex<Vec<String>>>,
    pcm_tx: &SyncSender<(Vec<i16>, u32)>,
    event_tx: &Sender<Event>,
    pcm: Vec<i16>,
) {
    match pcm_tx.try_send((pcm, OUTPUT_RATE)) {
        Ok(()) => {}
        Err(TrySendError::Full(_)) => {
            push(log, "ASR busy; recording dropped".into());
            voice_status(event_tx, "asr-busy");
        }
        Err(TrySendError::Disconnected(_)) => {
            push(log, "ASR worker disconnected".into());
            voice_status(event_tx, "speech-error");
        }
    }
}

fn voice_status(tx: &Sender<Event>, status: &str) {
    let _ = tx.send(Event::Voice {
        kind: "status".into(),
        msg: status.into(),
    });
}

fn find_char(
    chars: &std::collections::BTreeSet<Characteristic>,
    uuid: Uuid,
) -> Option<Characteristic> {
    chars.iter().find(|c| c.uuid == uuid).cloned()
}

async fn write(p: &Peripheral, c: &Characteristic, data: &[u8]) -> Result<()> {
    let kind = if c.properties.contains(CharPropFlags::WRITE_WITHOUT_RESPONSE) {
        WriteType::WithoutResponse
    } else {
        WriteType::WithResponse
    };
    p.write(c, data, kind).await?;
    Ok(())
}

fn push(log: &Arc<Mutex<Vec<String>>>, line: String) {
    info!("{line}");
    if let Ok(mut g) = log.lock() {
        g.push(line);
        let extra = g.len().saturating_sub(80);
        if extra > 0 {
            g.drain(..extra);
        }
    }
}
