//! Offline English recognition using only the packaged runtime and model.
//! No network requests, credentials or caller-supplied executable paths.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    path::{Component, Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
const MODEL_FILES: [&str; 4] = [
    "encoder.int8.onnx",
    "decoder.int8.onnx",
    "joiner.int8.onnx",
    "tokens.txt",
];
const OUTPUT_LIMIT: u64 = 2 * 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(600);
#[derive(Deserialize)]
struct BundleManifest {
    version: u32,
    engine: String,
    model: String,
    files: Vec<BundleFile>,
}
#[derive(Deserialize)]
struct BundleFile {
    path: String,
    sha256: String,
}
pub struct Recognizer {
    root: PathBuf,
}
#[derive(Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub start: u64,
    pub end: u64,
}
#[derive(Deserialize)]
struct Recognition {
    text: String,
    tokens: Vec<String>,
    timestamps: Vec<f64>,
    #[serde(default)]
    durations: Vec<f64>,
}

impl Recognizer {
    #[cfg(test)]
    pub fn open(root: PathBuf) -> Result<Self, String> {
        Self::open_cancellable(root, &AtomicBool::new(false))
    }
    pub fn open_cancellable(root: PathBuf, cancel: &AtomicBool) -> Result<Self, String> {
        let required = MODEL_FILES
            .iter()
            .map(|f| format!("model/{f}"))
            .chain([
                "runtime/sherpa-onnx-offline.exe".into(),
                "runtime/onnxruntime.dll".into(),
                "runtime/sherpa-onnx-vad.exe".into(),
                "model/silero_vad.onnx".into(),
            ])
            .collect::<Vec<_>>();
        verify_bundle_cancellable(&root, "parakeet-tdt-0.6b-v2-int8", &required, Some(cancel))?;
        Ok(Self { root })
    }
    pub fn transcribe(
        &self,
        wav: &[u8],
        source_start: u64,
        source_end: u64,
        ticks: u32,
        cancel: &AtomicBool,
    ) -> Result<Vec<Word>, String> {
        if cancel.load(Ordering::Acquire) {
            return Err("Caption generation canceled.".into());
        }
        if wav.len() <= 44 || wav.len() > 44 + 16000 * 2 * 120 {
            return Err("Invalid or oversized caption audio chunk.".into());
        }
        if ticks == 0
            || source_end <= source_start
            || &wav[..4] != b"RIFF"
            || &wav[8..16] != b"WAVEfmt "
            || &wav[36..40] != b"data"
            || u16::from_le_bytes(wav[20..22].try_into().unwrap()) != 1
            || u16::from_le_bytes(wav[22..24].try_into().unwrap()) != 1
            || u32::from_le_bytes(wav[24..28].try_into().unwrap()) != 16000
            || u16::from_le_bytes(wav[34..36].try_into().unwrap()) != 16
            || (wav.len() - 44) % 2 != 0
            || u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize != wav.len() - 44
        {
            return Err("Invalid caption audio format. Expected mono PCM16 at 16 kHz.".into());
        }
        let scratch = tempfile::Builder::new()
            .prefix("kelios-captions-")
            .tempdir()
            .map_err(|_| "Cannot create private caption working files.")?;
        let input = scratch.path().join("audio.wav");
        std::fs::write(&input, wav).map_err(|_| "Cannot prepare caption audio.")?;
        // Detect speech on the unmodified source clock; never concatenate
        // detected regions, which would discard the user's pauses.
        let mut vad = self.command("sherpa-onnx-vad.exe", scratch.path());
        vad.arg(path_arg(
            "--silero-vad-model=",
            &self.root.join("model/silero_vad.onnx"),
        ))
        .args([
            "--silero-vad-threshold=0.5",
            "--silero-vad-min-speech-duration=0.15",
            "--silero-vad-min-silence-duration=0.6",
            "--silero-vad-max-speech-duration=25",
        ])
        .arg(&input)
        .arg(scratch.path().join("discard.wav"));
        let detected = run_captured(
            vad.spawn().map_err(|_| "Cannot start speech detection.")?,
            cancel,
        )?;
        let sample_count = (wav.len() - 44) / 2;
        let ranges = speech_ranges(&detected.stderr, sample_count)?;
        if ranges.is_empty() {
            return Ok(Vec::new());
        }
        let mut command = self.command("sherpa-onnx-offline.exe", scratch.path());
        for (flag, name) in ["encoder", "decoder", "joiner", "tokens"]
            .into_iter()
            .zip(MODEL_FILES)
        {
            command.arg(path_arg(
                &format!("--{flag}="),
                &self.root.join("model").join(name),
            ));
        }
        command.args([
            "--model-type=nemo_transducer",
            "--decoding-method=greedy_search",
            "--debug=false",
        ]);
        let mut slices = Vec::new();
        for (i, (start, end)) in ranges.into_iter().enumerate() {
            if cancel.load(Ordering::Acquire) {
                return Err("Caption generation canceled.".into());
            }
            // Preserve context, then clamp captions to the detected speech span.
            let first = start.saturating_sub(1920);
            let last = end.saturating_add(1920).min(sample_count);
            let path = scratch.path().join(format!("speech-{i}.wav"));
            let pcm = &wav[44 + first * 2..44 + last * 2];
            let mut slice = wav[..44].to_vec();
            slice[4..8].copy_from_slice(&((pcm.len() + 36) as u32).to_le_bytes());
            slice[40..44].copy_from_slice(&(pcm.len() as u32).to_le_bytes());
            slice.extend_from_slice(pcm);
            std::fs::write(&path, slice).map_err(|_| "Cannot prepare speech region.")?;
            command.arg(path);
            slices.push((first, last, start, end));
        }
        let bytes = run_bounded(
            command
                .spawn()
                .map_err(|_| "Cannot start the packaged speech engine.")?,
            cancel,
        )?;
        let results = std::str::from_utf8(&bytes)
            .map_err(|_| "Invalid speech result encoding.")?
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect::<Vec<_>>();
        if results.len() != slices.len() {
            return Err(
                "Incomplete speech recognition result. Existing captions were kept.".into(),
            );
        }
        let at = |sample: usize| {
            source_start
                .saturating_add((sample as u64) * u64::from(ticks) / 16000)
                .min(source_end)
        };
        let mut words = Vec::new();
        for (result, (first, last, start, end)) in results.into_iter().zip(slices) {
            for mut word in aligned_words(result.as_bytes(), at(first), at(last), ticks)? {
                word.start = word.start.max(at(start));
                word.end = word.end.min(at(end));
                if word.end > word.start {
                    words.push(word);
                }
            }
        }
        Ok(words)
    }

    fn command(&self, name: &str, directory: &Path) -> Command {
        let mut command = Command::new(self.root.join("runtime").join(name));
        let threads = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .saturating_sub(1)
            .clamp(1, 4);
        let prefix = if name == "sherpa-onnx-vad.exe" {
            "vad-"
        } else {
            ""
        };
        command
            .arg(format!("--{prefix}num-threads={threads}"))
            .arg(format!("--{prefix}provider=cpu"))
            .current_dir(directory)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
            if let Some(system_root) = std::env::var_os("SystemRoot") {
                command.env("PATH", PathBuf::from(system_root).join("System32"));
            }
        }
        command
    }
}
fn verify_bundle_cancellable(
    root: &Path,
    model: &str,
    required: &[String],
    cancel: Option<&AtomicBool>,
) -> Result<(), String> {
    let check_cancel = || {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            Err("Caption generation canceled.".to_owned())
        } else {
            Ok(())
        }
    };
    check_cancel()?;
    if !cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        return Err("Local captions currently require Windows x64.".into());
    }
    let file = File::open(root.join("bundle.json")).map_err(
        |_| "Caption creation is unavailable in this installation. Update or reinstall Kelios.",
    )?;
    let mut bytes = Vec::new();
    file.take(64 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read the offline speech manifest.")?;
    if bytes.len() > 64 * 1024 {
        return Err("Invalid speech bundle manifest.".into());
    }
    let manifest: BundleManifest =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid speech bundle manifest.")?;
    if manifest.version != 1 || manifest.engine != "sherpa-onnx-1.13.8" || manifest.model != model {
        return Err("Unsupported speech pack. Reinstall the matching Kelios bundle.".into());
    }
    for path in required {
        if !manifest.files.iter().any(|f| &f.path == path) {
            return Err("The offline speech pack is incomplete.".into());
        }
    }
    // Corruption detection, not a signature. Pinned preparation inputs and
    // signed installers establish distribution provenance.
    for entry in manifest.files {
        let path = Path::new(&entry.path);
        if path
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err("Invalid speech bundle path.".into());
        }
        let mut file =
            File::open(root.join(path)).map_err(|_| "The offline speech pack is incomplete.")?;
        let mut hash = Sha256::new();
        let mut buffer = [0u8; 65536];
        loop {
            check_cancel()?;
            let count = file
                .read(&mut buffer)
                .map_err(|_| "Cannot read the speech pack.")?;
            if count == 0 {
                break;
            }
            hash.update(&buffer[..count]);
        }
        if format!("{:x}", hash.finalize()) != entry.sha256 {
            return Err(
                "The offline speech pack failed its integrity check. Reinstall Kelios.".into(),
            );
        }
    }
    Ok(())
}
struct ChildGuard(Child);
pub struct VoiceSynth {
    root: PathBuf,
}
impl VoiceSynth {
    #[cfg(test)]
    pub fn open(root: PathBuf) -> Result<Self, String> {
        Self::open_cancellable(root, &AtomicBool::new(false))
    }
    pub fn open_cancellable(root: PathBuf, cancel: &AtomicBool) -> Result<Self, String> {
        // Tauri's Windows resource directory is canonical (\\?\C:\...).
        // eSpeak appends POSIX separators internally, which breaks that prefix.
        // Resolve the same directory in a legacy-compatible form, without
        // blindly stripping device prefixes or changing the verified target.
        let root = dunce::canonicalize(&root)
            .map_err(|_| "The English voice pack is unavailable. Reinstall Kelios.")?;
        let required = [
            "runtime/sherpa-onnx-offline-tts.exe",
            "runtime/onnxruntime.dll",
            "model/model.onnx",
            "model/voices.bin",
            "model/tokens.txt",
            "model/espeak-ng-data/phontab",
            "model/espeak-ng-data/phonindex",
            "model/espeak-ng-data/phondata",
            "model/espeak-ng-data/en_dict",
            "licenses/Kokoro-LICENSE.txt",
            "licenses/GPL-3.0.txt",
            "sources/sherpa-onnx.tar.gz",
            "sources/espeak-ng.zip",
            "sources/piper-phonemize.zip",
        ]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
        verify_bundle_cancellable(&root, "kokoro-en-v0_19", &required, Some(cancel)).map_err(
            |_| {
                if cancel.load(Ordering::Acquire) {
                    "Voice creation canceled.".to_owned()
                } else {
                    "The English voice pack is missing or damaged. Reinstall Kelios.".to_owned()
                }
            },
        )?;
        Ok(Self { root })
    }
    #[cfg(test)]
    pub fn generate(&self, text: &str, output: &Path, cancel: &AtomicBool) -> Result<(), String> {
        self.generate_with_options(
            text,
            output,
            cancel,
            &kelios_project::NarrationOptions::default(),
        )
    }
    pub fn generate_with_options(
        &self,
        text: &str,
        output: &Path,
        cancel: &AtomicBool,
        options: &kelios_project::NarrationOptions,
    ) -> Result<(), String> {
        let speaker = options.validate()?;
        if text.trim().is_empty()
            || !text.chars().any(char::is_alphanumeric)
            || text.chars().count() > 4000
            || text.chars().any(|c| c.is_control() && !c.is_whitespace())
        {
            return Err("Enter some text, up to 4,000 characters.".into());
        }
        if cancel.load(Ordering::Acquire) {
            return Err("Voice creation canceled.".into());
        }
        // Kokoro's packaged English phonemizer handles ordinary words and
        // numerals locally; it does not use the former closed word dictionary.
        let normalized = text.replace(['\n', '\r'], " ").replace(['’', '‘'], "'");
        let mut command = Command::new(self.root.join("runtime/sherpa-onnx-offline-tts.exe"));
        for (flag, name) in [
            ("kokoro-model", "model.onnx"),
            ("kokoro-tokens", "tokens.txt"),
            ("kokoro-voices", "voices.bin"),
            ("kokoro-data-dir", "espeak-ng-data"),
        ] {
            let mut arg = std::ffi::OsString::from(format!("--{flag}="));
            arg.push(self.root.join("model").join(name));
            command.arg(arg);
        }
        let mut output_arg = std::ffi::OsString::from("--output-filename=");
        output_arg.push(output);
        command
            .args(["--provider=cpu", "--num-threads=2", "--debug=false"])
            .arg(format!("--sid={speaker}"))
            .arg(format!(
                "--speed={:.2}",
                f64::from(options.speed_percent) / 100.0
            ))
            .arg(output_arg)
            // Prefix whitespace prevents text beginning with '-' from being
            // interpreted as a worker option while preserving negative numbers.
            .arg(format!(" {normalized}"))
            .current_dir(output.parent().ok_or("Voice output is unavailable.")?)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
            if let Some(root) = std::env::var_os("SystemRoot") {
                command.env("PATH", PathBuf::from(root).join("System32"));
            }
        }
        run_captured_for(
            command
                .spawn()
                .map_err(|_| "Could not start voice creation.")?,
            cancel,
            SpeechTask::Voice,
        )?;
        let size = std::fs::metadata(output)
            .map_err(|_| "Voice creation produced no audio.")?
            .len();
        if !(45..=32 * 1024 * 1024).contains(&size) {
            return Err("Voice creation produced invalid audio.".into());
        }
        Ok(())
    }
}
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn read_bounded(reader: impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(OUTPUT_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read the speech engine result.")?;
    if bytes.len() as u64 > OUTPUT_LIMIT {
        return Err("Speech engine output exceeded its limit.".into());
    }
    Ok(bytes)
}
struct Captured {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}
fn run_bounded(child: Child, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    Ok(run_captured(child, cancel)?.stdout)
}
fn run_captured(child: Child, cancel: &AtomicBool) -> Result<Captured, String> {
    run_captured_for(child, cancel, SpeechTask::Captions)
}
#[derive(Clone, Copy)]
enum SpeechTask {
    Captions,
    Voice,
}
impl SpeechTask {
    fn canceled(self) -> &'static str {
        match self {
            Self::Captions => "Caption generation canceled. Existing captions were kept.",
            Self::Voice => "Voice creation canceled. No audio was added.",
        }
    }
    fn timeout(self) -> &'static str {
        match self {
            Self::Captions => "Local transcription timed out. Try a shorter audio clip.",
            Self::Voice => "Voice creation took too long. Try a shorter line.",
        }
    }
    fn failed(self) -> &'static str {
        match self {
            Self::Captions => "Local transcription failed. Check the speech pack and audio source.",
            Self::Voice => {
                "Voice creation failed. The local voice engine could not finish. Try again."
            }
        }
    }
}
fn run_captured_for(
    child: Child,
    cancel: &AtomicBool,
    task: SpeechTask,
) -> Result<Captured, String> {
    let mut child = ChildGuard(child);
    let stdout = child
        .0
        .stdout
        .take()
        .ok_or("Missing speech engine output.")?;
    let stderr = child
        .0
        .stderr
        .take()
        .ok_or("Missing speech engine diagnostics.")?;
    std::thread::scope(|scope| {
        let output = scope.spawn(|| read_bounded(stdout));
        let diagnostics = scope.spawn(|| read_bounded(stderr));
        let started = Instant::now();
        let status = loop {
            if cancel.load(Ordering::Acquire) || started.elapsed() > DEADLINE {
                let _ = child.0.kill();
                let _ = child.0.wait();
                return Err(if cancel.load(Ordering::Acquire) {
                    task.canceled()
                } else {
                    task.timeout()
                }
                .into());
            }
            match child.0.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => {
                    let _ = child.0.kill();
                    let _ = child.0.wait();
                    return Err("The speech engine stopped unexpectedly.".into());
                }
            }
        };
        let bytes = output
            .join()
            .map_err(|_| "Speech result reader failed.")??;
        let stderr = diagnostics
            .join()
            .map_err(|_| "Speech diagnostic reader failed.")??;
        if !status.success() {
            #[cfg(test)]
            eprintln!("Speech worker failed: {}", String::from_utf8_lossy(&stderr));
            return Err(task.failed().into());
        }
        Ok(Captured {
            stdout: bytes,
            stderr,
        })
    })
}
fn path_arg(prefix: &str, path: &Path) -> std::ffi::OsString {
    let mut arg = std::ffi::OsString::from(prefix);
    arg.push(path);
    arg
}

/// The pinned VAD executable writes only its numeric segment ranges to stderr,
/// alongside diagnostic text. Validate every range against the actual PCM.
fn speech_ranges(bytes: &[u8], samples: usize) -> Result<Vec<(usize, usize)>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "Invalid speech detection result.")?;
    let mut ranges = Vec::new();
    for line in text.lines() {
        let Some((a, b)) = line.trim().split_once(" -- ") else {
            continue;
        };
        let (Ok(start), Ok(end)) = (a.parse::<f64>(), b.parse::<f64>()) else {
            continue;
        };
        if !start.is_finite()
            || !end.is_finite()
            || start < 0.0
            || start >= end
            || end * 16000.0 > samples as f64 + 512.0
        {
            return Err("Invalid detected speech range.".into());
        }
        let start = (start * 16000.0).round() as usize;
        let end = ((end * 16000.0).round() as usize).min(samples);
        if end <= start
            || ranges.last().is_some_and(|&(_, previous)| start < previous)
            || ranges.len() >= 1000
        {
            return Err("Invalid or excessive speech regions.".into());
        }
        ranges.push((start, end));
    }
    Ok(ranges)
}

fn aligned_words(bytes: &[u8], offset: u64, end: u64, ticks: u32) -> Result<Vec<Word>, String> {
    if ticks == 0 || end <= offset {
        return Err("Invalid transcription timebase.".into());
    }
    let result: Recognition =
        serde_json::from_slice(bytes).map_err(|_| "Invalid local transcription result.")?;
    if result.tokens.len() != result.timestamps.len()
        || result.tokens.len() != result.durations.len()
        || result.tokens.len() > 10000
    {
        return Err("The speech engine returned invalid token alignment.".into());
    }
    if result.tokens.is_empty() {
        return if result.text.trim().is_empty() {
            Ok(Vec::new())
        } else {
            Err("The speech engine did not return timestamps.".into())
        };
    }
    let duration = (end - offset) as f64 / f64::from(ticks);
    let mut groups: Vec<(String, f64, f64)> = Vec::new();
    let mut previous = 0.0;
    let mut boundary = false;
    for ((token, time), span) in result
        .tokens
        .iter()
        .zip(&result.timestamps)
        .zip(&result.durations)
    {
        if !time.is_finite()
            || !span.is_finite()
            || *time < previous
            || *time < 0.0
            || *span < 0.0
            || *span > duration
            || *time > duration + 0.5
            || token.is_empty()
            || token.chars().any(char::is_control)
            || token.starts_with('<')
        {
            return Err("Invalid speech token or timestamp. Existing captions were kept.".into());
        }
        previous = *time;
        let normalized = token.replace('▁', " ");
        let starts_word = normalized.starts_with(' ') || boundary;
        let text = normalized.trim();
        if text.is_empty() {
            boundary = true;
            continue;
        }
        let punctuation = !text.chars().any(char::is_alphanumeric);
        if punctuation {
            if let Some(last) = groups.last_mut() {
                last.0.push_str(text);
            }
            continue;
        }
        boundary = false;
        if *time >= duration {
            return Err("Speech word lies outside its audio region.".into());
        }
        let finish = (*time + *span).min(duration);
        if starts_word || groups.is_empty() {
            groups.push((text.into(), *time, finish));
        } else if let Some(last) = groups.last_mut() {
            last.0.push_str(text);
            last.2 = last.2.max(finish);
        }
    }
    let mut words = Vec::new();
    for (i, (text, start, finish)) in groups.iter().enumerate() {
        let next = groups.get(i + 1).map_or(duration, |g| g.1);
        let a = offset + (*start * f64::from(ticks)).round() as u64;
        let b = (offset + (finish.min(next) * f64::from(ticks)).round() as u64).min(end);
        if b <= a {
            return Err(
                "The speech engine could not resolve a word boundary. Existing captions were kept."
                    .into(),
            );
        }
        words.push(Word {
            text: text.clone(),
            start: a,
            end: b,
        });
    }
    Ok(words)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn voice_worker_errors_never_claim_that_transcription_failed() {
        for message in [
            SpeechTask::Voice.failed(),
            SpeechTask::Voice.canceled(),
            SpeechTask::Voice.timeout(),
        ] {
            assert!(message.to_lowercase().contains("voice"));
            assert!(!message.to_lowercase().contains("transcription"));
            assert!(!message.to_lowercase().contains("caption"));
        }
    }
    #[cfg(windows)]
    #[test]
    fn unsuccessful_voice_child_uses_voice_specific_error() {
        use std::os::windows::process::CommandExt;
        let child = Command::new(
            PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/cmd.exe"),
        )
        .args(["/D", "/C", "exit", "/B", "1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x0800_0000)
        .spawn()
        .unwrap();
        let error = run_captured_for(child, &AtomicBool::new(false), SpeechTask::Voice)
            .err()
            .unwrap();
        assert_eq!(error, SpeechTask::Voice.failed());
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "Requires the verified offline voice pack; exercises Tauri-style resource paths"]
    fn voice_preview_works_from_canonical_windows_resource_directory() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources/voice")
            .canonicalize()
            .unwrap();
        assert!(root.to_string_lossy().starts_with(r"\\?\"));
        let synth = VoiceSynth::open(root).unwrap();
        assert!(!synth.root.to_string_lossy().starts_with(r"\\?\"));
        let scratch = tempfile::tempdir().unwrap();
        let output = scratch.path().join("preview.wav");
        synth
            .generate_with_options(
                "Hello! I'm your narrator. This is how your voiceover will sound.",
                &output,
                &AtomicBool::new(false),
                &kelios_project::NarrationOptions {
                    voice_id: "af".into(),
                    speed_percent: 100,
                },
            )
            .unwrap();
        let audio = std::fs::read(output).unwrap();
        assert!(audio.starts_with(b"RIFF") && audio.len() > 32000);
    }
    #[test]
    #[ignore = "Requires the verified offline voice pack and source archives"]
    fn english_voice_creates_audio_and_cancels() {
        let synth =
            VoiceSynth::open(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/voice"))
                .unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let output = scratch.path().join("voice.wav");
        synth
            .generate(
                "Hello. Your captions are ready.",
                &output,
                &AtomicBool::new(false),
            )
            .unwrap();
        let audio = std::fs::read(&output).unwrap();
        assert!(audio.starts_with(b"RIFF"));
        assert!(audio.len() > 32000);
        assert!(audio[44..].iter().any(|byte| *byte != 0));
        assert!(
            synth
                .generate(
                    "Hello",
                    &scratch.path().join("canceled.wav"),
                    &AtomicBool::new(true)
                )
                .unwrap_err()
                .contains("canceled")
        );
    }
    #[test]
    #[ignore = "Requires the verified offline Kokoro voice pack"]
    fn all_english_voices_and_speaking_speeds_generate_real_audio() {
        let synth =
            VoiceSynth::open(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/voice"))
                .unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let mut hashes = std::collections::HashSet::new();
        for voice in kelios_project::NARRATION_VOICES {
            let output = scratch.path().join(format!("{}.wav", voice.id));
            synth
                .generate_with_options(
                    "Hello. Your voiceover is ready.",
                    &output,
                    &cancel,
                    &kelios_project::NarrationOptions {
                        voice_id: voice.id.into(),
                        speed_percent: 100,
                    },
                )
                .unwrap();
            let bytes = std::fs::read(&output).unwrap();
            assert!(bytes.starts_with(b"RIFF") && bytes.len() > 32000);
            assert!(bytes[44..].iter().any(|value| *value != 0));
            assert!(
                hashes.insert(format!("{:x}", Sha256::digest(&bytes))),
                "Each selectable speaker must produce distinct speech"
            );
            eprintln!("Qualified speaker {}: {} bytes", voice.id, bytes.len());
        }
        let mut durations = Vec::new();
        for speed_percent in [75, 100, 150] {
            let output = scratch.path().join(format!("speed-{speed_percent}.wav"));
            synth
                .generate_with_options(
                    "One hundred sixteen project tests passed.",
                    &output,
                    &cancel,
                    &kelios_project::NarrationOptions {
                        speed_percent,
                        ..Default::default()
                    },
                )
                .unwrap();
            let duration = kelios_encode::probe_media(&output).unwrap().duration_s;
            assert!(duration > 0.0);
            durations.push(duration);
        }
        assert!(
            durations[0] > durations[1] && durations[1] > durations[2],
            "Speaking speed must change synthesized duration"
        );
        let number = scratch.path().join("number.wav");
        synth
            .generate("116 project tests passed.", &number, &cancel)
            .unwrap();
        let number_duration = kelios_encode::probe_media(&number).unwrap().duration_s;
        // A skipped number is much shorter than its fully spoken equivalent.
        assert!(number_duration >= durations[1] * 0.8 && number_duration <= durations[1] * 1.3);
        eprintln!("Speed durations: {durations:?}; spoken 116: {number_duration}");
    }
    #[test]
    #[ignore = "Requires the verified local English pack; no network access in this test"]
    fn packaged_english_model_transcribes_and_cancels() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/speech");
        let recognizer = Recognizer::open(root.clone()).unwrap();
        let wav = std::fs::read(root.join("model/test_wavs/0.wav")).unwrap();
        let duration = (wav.len() - 44) as u64 * 1_000_000 / 32000;
        let words = recognizer
            .transcribe(&wav, 0, duration, 1_000_000, &AtomicBool::new(false))
            .unwrap();
        assert!(words.len() > 10);
        assert!(
            words.iter().any(|w| w.text.eq_ignore_ascii_case("Well,")),
            "{words:?}"
        );
        assert!(words.windows(2).all(|w| w[0].end <= w[1].start));
        assert!(words.last().unwrap().end <= duration);
        assert!(
            recognizer
                .transcribe(&wav, 0, duration, 1_000_000, &AtomicBool::new(true))
                .unwrap_err()
                .contains("canceled")
        );
    }
    #[test]
    fn subwords_use_reported_onsets_without_filling_silence() {
        let json = r#"{"text":"HELLO WORLD","tokens":["▁HE","LLO","▁WORLD"],"timestamps":[0.2,0.4,1.8],"durations":[0.2,0.3,0.4]}"#;
        let words = aligned_words(json.as_bytes(), 5_000_000, 8_000_000, 1_000_000).unwrap();
        assert_eq!(
            words,
            vec![
                Word {
                    text: "HELLO".into(),
                    start: 5_200_000,
                    end: 5_700_000
                },
                Word {
                    text: "WORLD".into(),
                    start: 6_800_000,
                    end: 7_200_000
                }
            ]
        );
    }
    #[test]
    fn whitespace_boundaries_and_punctuation_preserve_word_durations() {
        let json=br#"{"text":"Extra editing.","tokens":[" Extra"," ","ed","iting","."],"timestamps":[0.2,0.7,0.8,1.0,1.4],"durations":[0.3,0.1,0.2,0.2,0.0]}"#;
        let words = aligned_words(json, 0, 2_000_000, 1_000_000).unwrap();
        assert_eq!(
            words,
            vec![
                Word {
                    text: "Extra".into(),
                    start: 200_000,
                    end: 500_000
                },
                Word {
                    text: "editing.".into(),
                    start: 800_000,
                    end: 1_200_000
                }
            ]
        );
    }
    #[test]
    fn speech_ranges_preserve_leading_silence_and_reject_invalid_detection() {
        assert_eq!(
            speech_ranges(b"diagnostics\n3.050 -- 3.720\n4.298 -- 11.080\n", 200_000).unwrap(),
            vec![(48800, 59520), (68768, 177280)]
        );
        assert!(
            speech_ranges(b"diagnostics only", 16000)
                .unwrap()
                .is_empty()
        );
        for bytes in [
            b"0.900 -- 0.200".as_slice(),
            b"-1.000 -- 0.400",
            b"0.000 -- 9.000",
            b"0.100 -- 0.500\n0.400 -- 0.600",
        ] {
            assert!(speech_ranges(bytes, 16000).is_err());
        }
    }
    #[test]
    fn invalid_durations_are_rejected_without_inventing_word_ends() {
        for json in [
            r#"{"text":"X","tokens":[" X"],"timestamps":[0.2]}"#,
            r#"{"text":"X","tokens":[" X"],"timestamps":[0.2],"durations":[-0.1]}"#,
            r#"{"text":"X","tokens":[" X"],"timestamps":[0.2],"durations":[0]}"#,
        ] {
            assert!(aligned_words(json.as_bytes(), 0, 1_000_000, 1_000_000).is_err());
        }
    }
    #[test]
    fn cancel_before_pack_validation_never_loads_a_model() {
        assert!(
            Recognizer::open_cancellable(PathBuf::from("unused"), &AtomicBool::new(true))
                .err()
                .unwrap()
                .contains("canceled")
        );
    }

    #[test]
    #[ignore = "Requires the local model pack and a user-provided recording; never uploads audio"]
    fn user_recording_reports_quality_and_preserves_speech_timing() {
        let path = std::env::var_os("KELIOS_CAPTION_TEST_WAV")
            .expect("Set KELIOS_CAPTION_TEST_WAV to the original microphone WAV");
        let cancel = AtomicBool::new(false);
        let wav = kelios_encode::extract_analysis_audio_wav(Path::new(&path), 0.0, 120.0, &cancel)
            .unwrap();
        let duration = ((wav.len() - 44) / 2) as u64 * 1_000_000 / 16000;
        let recognizer =
            Recognizer::open(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/speech"))
                .unwrap();
        let words = recognizer
            .transcribe(&wav, 0, duration, 1_000_000, &cancel)
            .unwrap();
        assert!(!words.is_empty());
        assert!(words.windows(2).all(|w| w[0].end <= w[1].start));
        if let Ok(minimum) = std::env::var("KELIOS_CAPTION_MIN_START") {
            assert!(
                words[0].start as f64 / 1e6 >= minimum.parse::<f64>().unwrap(),
                "Caption appeared before the reference speech onset"
            );
        }
        for word in &words {
            eprintln!(
                "{:.3}–{:.3}: {}",
                word.start as f64 / 1e6,
                word.end as f64 / 1e6,
                word.text
            );
        }
        if let Ok(expected) = std::env::var("KELIOS_CAPTION_EXPECTED_TEXT") {
            let normalize = |text: &str| {
                text.split_whitespace()
                    .map(|word| {
                        word.trim_matches(|c: char| !c.is_alphanumeric())
                            .to_lowercase()
                    })
                    .collect::<Vec<_>>()
            };
            let text = words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let reference = normalize(&expected);
            let actual = normalize(&text);
            assert!(!reference.is_empty());
            let mut distance = (0..=reference.len()).collect::<Vec<_>>();
            for (i, word) in actual.iter().enumerate() {
                let mut next = vec![i + 1; reference.len() + 1];
                for (j, reference_word) in reference.iter().enumerate() {
                    next[j + 1] = (distance[j + 1] + 1)
                        .min(next[j] + 1)
                        .min(distance[j] + usize::from(word != reference_word));
                }
                distance = next;
            }
            let wer = distance[reference.len()] as f64 / reference.len() as f64;
            let maximum = std::env::var("KELIOS_CAPTION_MAX_WER")
                .map_or(0.0, |value| value.parse::<f64>().unwrap());
            assert!(maximum.is_finite() && (0.0..=1.0).contains(&maximum));
            eprintln!(
                "Measured word error rate: {:.1}% (reference: {expected}; actual: {text})",
                wer * 100.0
            );
            assert!(
                wer <= maximum,
                "Recognition quality gate failed: measured {wer:.3}, allowed {maximum:.3}"
            );
        }
    }
    #[test]
    #[ignore = "Requires the verified local English pack"]
    fn cancel_during_inference_terminates_promptly() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/speech");
        let recognizer = Recognizer::open(root.clone()).unwrap();
        let wav = std::fs::read(root.join("model/test_wavs/0.wav")).unwrap();
        let duration = (wav.len() - 44) as u64 * 1_000_000 / 32000;
        let cancel = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(100));
                cancel.store(true, Ordering::Release);
            });
            let started = Instant::now();
            let error = recognizer
                .transcribe(&wav, 0, duration, 1_000_000, &cancel)
                .unwrap_err();
            assert!(error.contains("canceled"));
            assert!(started.elapsed() < Duration::from_secs(3));
        });
    }
    #[test]
    fn rejects_missing_reversed_and_out_of_range_alignment() {
        for json in [
            r#"{"text":"X","tokens":["X"],"timestamps":[]}"#,
            r#"{"text":"X","tokens":["X"],"timestamps":[-1]}"#,
            r#"{"text":"X","tokens":["X"],"timestamps":[3]}"#,
            r#"{"text":"X","tokens":["X","Y"],"timestamps":[0.5,0.2]}"#,
        ] {
            assert!(aligned_words(json.as_bytes(), 0, 2_000_000, 1_000_000).is_err());
        }
        assert!(
            aligned_words(
                br#"{"text":"","tokens":[],"timestamps":[]}"#,
                0,
                2_000_000,
                1_000_000
            )
            .unwrap()
            .is_empty()
        );
    }
    #[test]
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    fn integrity_check_rejects_modified_model_before_execution() {
        let fixture = tempfile::tempdir().unwrap();
        let paths = MODEL_FILES
            .iter()
            .map(|name| format!("model/{name}"))
            .chain([
                "runtime/sherpa-onnx-offline.exe".into(),
                "runtime/onnxruntime.dll".into(),
                "runtime/sherpa-onnx-vad.exe".into(),
                "model/silero_vad.onnx".into(),
            ])
            .collect::<Vec<_>>();
        let mut files = Vec::new();
        for path in &paths {
            let target = fixture.path().join(path);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(&target, b"fixture").unwrap();
            files.push(serde_json::json!({"path":path,"sha256":format!("{:x}",Sha256::digest(b"fixture"))}));
        }
        std::fs::write(fixture.path().join("bundle.json"), serde_json::to_vec(&serde_json::json!({
            "version":1,"engine":"sherpa-onnx-1.13.8","model":"parakeet-tdt-0.6b-v2-int8","files":files,
        })).unwrap()).unwrap();
        assert!(Recognizer::open(fixture.path().to_path_buf()).is_ok());
        std::fs::write(fixture.path().join(&paths[0]), b"corrupted").unwrap();
        assert!(
            Recognizer::open(fixture.path().to_path_buf())
                .err()
                .unwrap()
                .contains("integrity check")
        );
    }
}
