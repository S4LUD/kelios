//! Continuous local audio is decoded in a persistent, isolated process. The
//! installed Parakeet model is non-streaming: provisional text is refreshed
//! per utterance; only VAD-finalized speech is saved as a committed segment.
use std::{
    fs::File,
    sync::atomic::{AtomicBool, Ordering},
};
mod bundle;
const MODEL_FILES: [&str; 4] = [
    "encoder.int8.onnx",
    "decoder.int8.onnx",
    "joiner.int8.onnx",
    "tokens.txt",
];
mod ffi;
mod native;
use native::Native;
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    io::{BufRead, Read, Write},
    path::Path,
};

#[derive(Serialize, Deserialize, Default)]
pub struct Packet {
    pub at_ms: u64,
    pub mic: Vec<f32>,
    pub system: Vec<f32>,
    #[serde(default)]
    pub flush: bool,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    Ready,
    Progress {
        at_ms: u64,
    },
    Partial {
        source: String,
        text: String,
    },
    Segment {
        source: String,
        start_ms: u64,
        end_ms: u64,
        text: String,
    },
    Error {
        message: String,
    },
    Done,
}
fn emit(event: &Event) -> Result<(), String> {
    let mut output = std::io::stdout().lock();
    serde_json::to_writer(&mut output, event).map_err(|_| "Cannot send transcript update.")?;
    output
        .write_all(b"\n")
        .and_then(|_| output.flush())
        .map_err(|_| "The transcript window disconnected.".into())
}
struct Channel<'a> {
    native: &'a Native,
    vad: *const std::ffi::c_void,
    source: &'static str,
    clock: u64,
    base: u64,
    ring: VecDeque<f32>,
    draft_start: Option<u64>,
    preview_at: u64,
}
impl<'a> Channel<'a> {
    fn new(native: &'a Native, root: &Path, source: &'static str) -> Result<Self, String> {
        Ok(Self {
            native,
            vad: native.vad(root)?,
            source,
            clock: 0,
            base: 0,
            ring: VecDeque::new(),
            draft_start: None,
            preview_at: 0,
        })
    }
    fn accept(
        &mut self,
        samples: &[f32],
        flush: bool,
        send: &mut impl FnMut(Event) -> Result<(), String>,
    ) -> Result<(), String> {
        if samples.len() > 3200 || samples.iter().any(|s| !s.is_finite() || s.abs() > 1.0) {
            return Err("Invalid live audio packet.".into());
        }
        self.ring.extend(samples);
        self.clock += samples.len() as u64;
        while self.ring.len() > 16000 * 20 {
            self.ring.pop_front();
        }
        unsafe {
            if !samples.is_empty() {
                (self.native.vad_accept)(self.vad, samples.as_ptr(), samples.len() as i32);
            }
            if flush {
                (self.native.vad_flush)(self.vad);
            }
            while (self.native.vad_empty)(self.vad) == 0 {
                let segment = (self.native.vad_front)(self.vad);
                if segment.is_null() {
                    return Err("Invalid detected speech segment.".into());
                }
                let valid = (*segment).start >= 0
                    && (*segment).n > 0
                    && (*segment).n <= 16000 * 20
                    && !(*segment).samples.is_null();
                if !valid {
                    (self.native.vad_destroy_segment)(segment);
                    return Err("Invalid detected speech duration.".into());
                }
                let start = self.base + (*segment).start as u64;
                let end = (start + (*segment).n as u64).min(self.clock);
                let text = self.native.decode(std::slice::from_raw_parts(
                    (*segment).samples,
                    (*segment).n as usize,
                ));
                (self.native.vad_destroy_segment)(segment);
                (self.native.vad_pop)(self.vad);
                let text = text?;
                if !text.is_empty() {
                    send(Event::Segment {
                        source: self.source.into(),
                        start_ms: start / 16,
                        end_ms: end / 16,
                        text,
                    })?;
                }
                self.draft_start = None;
                send(Event::Partial {
                    source: self.source.into(),
                    text: String::new(),
                })?;
            }
            if (self.native.vad_detected)(self.vad) != 0 && !flush {
                let start = *self
                    .draft_start
                    .get_or_insert(self.clock.saturating_sub(samples.len() as u64 + 8000));
                if self.clock.saturating_sub(self.preview_at) >= 32_000
                    && self.clock.saturating_sub(start) >= 16_000
                {
                    self.preview_at = self.clock;
                    let skip = start
                        .saturating_sub(self.clock.saturating_sub(self.ring.len() as u64))
                        as usize;
                    let audio = self.ring.iter().skip(skip).copied().collect::<Vec<_>>();
                    if !audio.is_empty() {
                        send(Event::Partial {
                            source: self.source.into(),
                            text: self.native.decode(&audio)?,
                        })?;
                    }
                }
            }
            if flush
                || (self.clock - self.base > 16000 * 3600
                    && (self.native.vad_detected)(self.vad) == 0)
            {
                (self.native.vad_reset)(self.vad);
                self.base = self.clock;
                self.draft_start = None;
                self.ring.clear();
                send(Event::Partial {
                    source: self.source.into(),
                    text: String::new(),
                })?;
            }
        }
        Ok(())
    }
}
impl Drop for Channel<'_> {
    fn drop(&mut self) {
        unsafe {
            (self.native.destroy_vad)(self.vad);
        }
    }
}

pub fn worker(root: &Path) -> Result<(), String> {
    let native = Native::open(root)?;
    let mut mic = Channel::new(&native, root, "microphone")?;
    let mut system = Channel::new(&native, root, "system")?;
    emit(&Event::Ready)?;
    let mut send = |event| emit(&event);
    let input = std::io::stdin();
    let mut input = input.lock();
    let mut line = Vec::new();
    let mut progress = 0;
    loop {
        line.clear();
        let count = (&mut input)
            .take(256_001)
            .read_until(b'\n', &mut line)
            .map_err(|_| "Cannot read live audio.")?;
        if count == 0 {
            break;
        }
        if count > 256_000 || line.last() != Some(&b'\n') {
            return Err("Oversized live audio request.".into());
        }
        let packet: Packet =
            serde_json::from_slice(&line).map_err(|_| "Invalid live audio request.")?;
        if packet.mic.len() != packet.system.len() {
            return Err("Live audio sources lost synchronization.".into());
        }
        mic.accept(&packet.mic, packet.flush, &mut send)?;
        system.accept(&packet.system, packet.flush, &mut send)?;
        if packet.at_ms >= progress + 1000 {
            progress = packet.at_ms;
            emit(&Event::Progress { at_ms: progress })?;
        }
    }
    mic.accept(&[], true, &mut send)?;
    system.accept(&[], true, &mut send)?;
    emit(&Event::Done)
}
pub fn run() {
    let mut args = std::env::args_os();
    args.next();
    let result = args
        .next()
        .ok_or_else(|| "Missing local speech pack.".to_owned())
        .and_then(|root| worker(Path::new(&root)));
    if let Err(message) = result {
        let _ = emit(&Event::Error { message });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installed_model_recognizes_continuous_packets_and_flushes_the_tail() {
        if std::env::var_os("KELIOS_TEST_LIVE_SPEECH").is_none() {
            return;
        }
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../src-tauri/resources/speech");
        let wav = std::fs::read(root.join("model/test_wavs/0.wav")).unwrap();
        let samples = wav[44..]
            .chunks_exact(2)
            .map(|v| i16::from_le_bytes([v[0], v[1]]) as f32 / 32768.0)
            .collect::<Vec<_>>();
        let native = Native::open(&root).unwrap();
        let mut channel = Channel::new(&native, &root, "microphone").unwrap();
        let mut events = Vec::new();
        for chunk in samples.chunks(1600) {
            channel
                .accept(chunk, false, &mut |event| {
                    events.push(event);
                    Ok(())
                })
                .unwrap();
        }
        channel
            .accept(&[], true, &mut |event| {
                events.push(event);
                Ok(())
            })
            .unwrap();
        let text = events
            .iter()
            .filter_map(|event| {
                if let Event::Segment { text, .. } = event {
                    Some(text.as_str())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        assert!(text.len() > 20, "{events:?}");
        println!("Recognized speech: {text}");
    }
}
