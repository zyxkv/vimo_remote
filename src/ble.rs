use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use btleplug::api::{
    Central, CharPropFlags, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType,
};
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures::StreamExt;
use tokio::time::sleep;
use tracing::{info, warn};
use uuid::Uuid;

use crate::atvv::{self, Adpcm, Caps};
use crate::device;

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

pub async fn run_atvv(log: Arc<Mutex<Vec<String>>>, pcm_tx: Sender<(Vec<i16>, u32)>) {
    loop {
        if let Err(err) = atvv_session(&log, &pcm_tx).await {
            push(&log, format!("ATVV: {err}"));
            warn!("ATVV: {err:#}");
        }
        sleep(Duration::from_secs(12)).await;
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
    for p in adapter.peripherals().await? {
        let name = p
            .properties()
            .await?
            .and_then(|x| x.local_name)
            .unwrap_or_default();
        if device::name_looks_like_rc003(&name) {
            return Ok(Some(p));
        }
    }
    Ok(None)
}

async fn atvv_session(log: &Arc<Mutex<Vec<String>>>, pcm_tx: &Sender<(Vec<i16>, u32)>) -> Result<()> {
    let adapter = adapter().await?;
    let mut found = find_remote(&adapter).await?;
    if found.is_none() {
        adapter.start_scan(ScanFilter::default()).await?;
    }
    for _ in 0..25 {
        if found.is_some() {
            break;
        }
        sleep(Duration::from_millis(400)).await;
        found = find_remote(&adapter).await?;
    }
    adapter.stop_scan().await.ok();
    let peripheral = found.ok_or_else(|| anyhow::anyhow!("scan timeout"))?;
    let name = peripheral
        .properties()
        .await?
        .and_then(|p| p.local_name)
        .unwrap_or_else(|| "RC003".into());
    push(log, format!("ATVV connecting {name}"));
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
    peripheral.subscribe(&audio).await?;
    peripheral.subscribe(&ctrl).await?;
    write(&peripheral, &tx, atvv::GET_CAPS).await?;
    push(log, "ATVV subscribed".into());

    let mut caps = Caps {
        version: 0x0100,
        codec: 0x02,
        frame_size: 120,
        sample_rate: 16_000,
    };
    let mut decoder = Adpcm::default();
    let mut pcm = Vec::new();
    let mut pending = Vec::new();
    let mut streaming = false;
    let mut notifications = peripheral.notifications().await?;
    while let Some(n) = notifications.next().await {
        if n.uuid == ctrl_u {
            match n.value.first().copied() {
                Some(0x0B) => {
                    if let Some(c) = Caps::parse(&n.value) {
                        caps = c;
                        push(
                            log,
                            format!(
                                "ATVV caps v={} codec={} {}Hz",
                                caps.version, caps.codec, caps.sample_rate
                            ),
                        );
                    }
                }
                Some(0x08) => write(&peripheral, &tx, &caps.mic_open()).await?,
                Some(0x04) => {
                    decoder = Adpcm::default();
                    pcm.clear();
                    pending.clear();
                    streaming = true;
                    push(log, "record start".into());
                }
                Some(0x00) => {
                    streaming = false;
                    push(log, format!("record stop samples={}", pcm.len()));
                    let _ = pcm_tx.send((std::mem::take(&mut pcm), caps.sample_rate));
                }
                Some(0x0A) if n.value.len() >= 7 => {
                    let pred = i16::from_be_bytes([n.value[4], n.value[5]]) as i32;
                    decoder.reset(pred, n.value[6] as i32);
                    pending.clear();
                }
                _ => {}
            }
        } else if n.uuid == audio_u && streaming {
            pending.extend_from_slice(&n.value);
            while pending.len() >= caps.frame_size {
                let frame: Vec<u8> = pending.drain(..caps.frame_size).collect();
                pcm.extend(decoder.decode(&frame));
            }
        }
    }
    Ok(())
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
