//! Run a user-configured speech recognizer for decoded RC003 PCM.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};
use uuid::Uuid;

use crate::atvv::write_wav;

const MIN_AUDIO_MS: usize = 400;
const MAX_AUDIO_SECONDS: usize = 60;
const MAX_ASR_OUTPUT_BYTES: usize = 64 * 1024;
const MAX_ASR_ERROR_BYTES: usize = 16 * 1024;
const MAX_TRANSCRIPT_CHARS: usize = 4096;

struct TempWav(PathBuf);

impl TempWav {
    fn create(samples: &[i16], sample_rate: u32) -> Result<Self> {
        let directory = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let path = directory.join(format!(
            "xiaomi-vibe-{}-{}.wav",
            std::process::id(),
            Uuid::new_v4()
        ));
        let temporary = Self(path);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600);
        let mut file = options
            .open(temporary.path())
            .with_context(|| format!("create temporary WAV {}", temporary.path().display()))?;
        file.write_all(&write_wav(samples, sample_rate))
            .with_context(|| format!("write temporary WAV {}", temporary.path().display()))?;
        Ok(temporary)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempWav {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub fn transcribe(samples: &[i16], sample_rate: u32, command: &str) -> Result<String> {
    if command.trim().is_empty() {
        bail!("ASR command is not configured");
    }
    if sample_rate == 0 {
        bail!("invalid sample rate");
    }
    let minimum = sample_rate as usize * MIN_AUDIO_MS / 1000;
    if samples.len() < minimum {
        bail!("recording is too short");
    }
    let peak = samples
        .iter()
        .map(|&sample| (sample as i32).abs())
        .max()
        .unwrap_or(0);
    if peak < 64 {
        bail!("recording is silent");
    }

    // Bound both memory passed to the recognizer and worst-case inference time.
    let maximum = sample_rate as usize * MAX_AUDIO_SECONDS;
    let samples = if samples.len() > maximum {
        &samples[..maximum]
    } else {
        samples
    };
    let wav = TempWav::create(samples, sample_rate)?;
    let mut argv = shell_words::split(command).context("parse ASR command")?;
    if argv.is_empty() {
        bail!("ASR command is empty");
    }
    let executable = argv.remove(0);
    let wav_path = wav.path().to_string_lossy();
    let args = argv
        .into_iter()
        .map(|arg| arg.replace("{wav}", &wav_path))
        .collect::<Vec<_>>();
    let mut child = Command::new("/usr/bin/timeout")
        .args(["--signal=KILL", "--", "120s", &executable])
        .args(args)
        .env("XIAOMI_VIBE_WAV", wav.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("run ASR command")?;
    let stdout = child.stdout.take().context("capture ASR stdout")?;
    let stderr = child.stderr.take().context("capture ASR stderr")?;
    let stdout_reader = std::thread::spawn(move || read_bounded(stdout, MAX_ASR_OUTPUT_BYTES));
    let stderr_reader = std::thread::spawn(move || read_bounded(stderr, MAX_ASR_ERROR_BYTES));
    let status = child.wait().context("wait for ASR command")?;
    let stdout = stdout_reader
        .join()
        .map_err(|_| anyhow::anyhow!("ASR stdout reader panicked"))??;
    let stderr = stderr_reader
        .join()
        .map_err(|_| anyhow::anyhow!("ASR stderr reader panicked"))??;

    if stdout.len() > MAX_ASR_OUTPUT_BYTES {
        bail!("ASR output is too large");
    }
    if !status.success() {
        let stderr = String::from_utf8_lossy(&stderr);
        let detail = stderr.trim().chars().take(500).collect::<String>();
        bail!(
            "ASR command failed with {}{}{}",
            status,
            if detail.is_empty() { "" } else { ": " },
            detail
        );
    }

    let raw = String::from_utf8(stdout).context("ASR output is not UTF-8")?;
    let text = sanitize_transcript(&raw);
    if text.is_empty() {
        bail!("ASR returned no text");
    }
    Ok(text)
}

fn read_bounded(input: impl Read, maximum: usize) -> Result<Vec<u8>> {
    let mut output = Vec::with_capacity(maximum.min(8192));
    input
        .take(maximum as u64 + 1)
        .read_to_end(&mut output)
        .context("read ASR process output")?;
    Ok(output)
}

fn sanitize_transcript(raw: &str) -> String {
    let mut output = String::new();
    let mut pending_space = false;
    for character in raw.chars() {
        if character.is_whitespace() {
            pending_space = !output.is_empty();
            continue;
        }
        if character.is_control() {
            continue;
        }
        if pending_space {
            output.push(' ');
            pending_space = false;
        }
        if output.chars().count() >= MAX_TRANSCRIPT_CHARS {
            break;
        }
        output.push(character);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invokes_command_and_trims_text() {
        let samples = vec![1_000i16; 8_000];
        let text = transcribe(&samples, 16_000, "/usr/bin/stat -c %s {wav}").unwrap();
        assert_eq!(text.parse::<usize>().unwrap(), 44 + samples.len() * 2);
    }

    #[test]
    fn normalizes_multiline_output() {
        let samples = vec![1_000i16; 8_000];
        let text = transcribe(
            &samples,
            16_000,
            "/usr/bin/printf '  hello\\nworld\\tthere\\007  '",
        )
        .unwrap();
        assert_eq!(text, "hello world there");
    }

    #[test]
    fn rejects_short_audio() {
        let err = transcribe(&[0; 100], 16_000, "printf ignored").unwrap_err();
        assert!(err.to_string().contains("too short"));
    }
}
