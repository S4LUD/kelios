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
    "encoder-epoch-99-avg-1.int8.onnx",
    "decoder-epoch-99-avg-1.int8.onnx",
    "joiner-epoch-99-avg-1.int8.onnx",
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
}

impl Recognizer {
    pub fn open(root: PathBuf) -> Result<Self, String> {
        let required = MODEL_FILES
            .iter()
            .map(|f| format!("model/{f}"))
            .chain([
                "runtime/sherpa-onnx-offline.exe".into(),
                "runtime/onnxruntime.dll".into(),
            ])
            .collect::<Vec<_>>();
        verify_bundle(&root, "zipformer-en-2023-06-26-int8", &required)?;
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
        let scratch = tempfile::Builder::new()
            .prefix("kelios-captions-")
            .tempdir()
            .map_err(|_| "Cannot create private caption working files.")?;
        let input = scratch.path().join("audio.wav");
        std::fs::write(&input, wav).map_err(|_| "Cannot prepare caption audio.")?;
        let threads = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .saturating_sub(1)
            .clamp(1, 4);
        let mut command = Command::new(self.root.join("runtime/sherpa-onnx-offline.exe"));
        for (flag, name) in ["encoder", "decoder", "joiner", "tokens"]
            .into_iter()
            .zip(MODEL_FILES)
        {
            let mut arg = std::ffi::OsString::from(format!("--{flag}="));
            arg.push(self.root.join("model").join(name));
            command.arg(arg);
        }
        command
            .args([
                "--provider=cpu",
                "--decoding-method=greedy_search",
                "--debug=false",
            ])
            .arg(format!("--num-threads={threads}"))
            .arg(&input)
            .current_dir(scratch.path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
            // Required DLLs sit beside the executable; never load PATH/CWD DLLs.
            if let Some(system_root) = std::env::var_os("SystemRoot") {
                command.env("PATH", PathBuf::from(system_root).join("System32"));
            }
        }
        let child = command
            .spawn()
            .map_err(|_| "Cannot start the packaged speech engine.")?;
        aligned_words(
            &run_bounded(child, cancel)?,
            source_start,
            source_end,
            ticks,
        )
    }
}
fn verify_bundle(root: &Path, model: &str, required: &[String]) -> Result<(), String> {
    if !cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        return Err("Local captions currently require Windows x64.".into());
    }
    let file = File::open(root.join("bundle.json")).map_err(|_| {
        "Caption creation is unavailable in this installation. Update or reinstall Kelios."
    })?;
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
    words: std::collections::HashSet<String>,
}
impl VoiceSynth {
    pub fn open(root: PathBuf) -> Result<Self, String> {
        let required = [
            "runtime/sherpa-onnx-offline-tts.exe",
            "runtime/onnxruntime.dll",
            "model/vits-ljs.int8.onnx",
            "model/tokens.txt",
            "model/lexicon.txt",
            "licenses/GPL-3.0.txt",
            "sources/sherpa-onnx.tar.gz",
            "sources/espeak-ng.zip",
            "sources/piper-phonemize.zip",
        ]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
        verify_bundle(&root, "vits-ljs-int8", &required).map_err(|_| {
            "The English voice pack is missing or damaged. Reinstall Kelios.".to_owned()
        })?;
        let lexicon = std::fs::read_to_string(root.join("model/lexicon.txt"))
            .map_err(|_| "The English voice pack is unavailable.")?;
        let words = lexicon
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .map(|word| word.to_lowercase())
            .collect();
        Ok(Self { root, words })
    }
    pub fn generate(&self, text: &str, output: &Path, cancel: &AtomicBool) -> Result<(), String> {
        if text.trim().is_empty()
            || text.chars().count() > 4000
            || text.chars().any(|c| c.is_control() && !c.is_whitespace())
        {
            return Err("Enter some text, up to 4,000 characters.".into());
        }
        if cancel.load(Ordering::Acquire) {
            return Err("Voice creation canceled.".into());
        }
        // Never silently omit out-of-dictionary words in this lexicon voice.
        let normalized = text.replace(['-', '—', '\n', '\r'], " ").replace(['’','‘'],"'");
        for part in normalized.split_whitespace() {
            let word = part
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase();
            if word.is_empty() {
                continue;
            }
            if !self.words.contains(&word) {
                return Err(format!(
                    "Please try another spelling for “{word}”. Write numbers as words."
                ));
            }
        }
        let mut command = Command::new(self.root.join("runtime/sherpa-onnx-offline-tts.exe"));
        for (flag, name) in [
            ("vits-model", "vits-ljs.int8.onnx"),
            ("vits-tokens", "tokens.txt"),
            ("vits-lexicon", "lexicon.txt"),
        ] {
            let mut arg = std::ffi::OsString::from(format!("--{flag}="));
            arg.push(self.root.join("model").join(name));
            command.arg(arg);
        }
        let mut output_arg = std::ffi::OsString::from("--output-filename=");
        output_arg.push(output);
        command
            .args(["--provider=cpu", "--num-threads=2", "--debug=false"])
            .arg(output_arg)
            .arg(normalized)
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
        run_bounded(
            command
                .spawn()
                .map_err(|_| "Could not start voice creation.")?,
            cancel,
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
fn run_bounded(child: Child, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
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
                    "Caption generation canceled. Existing captions were kept."
                } else {
                    "Local transcription timed out. Try a shorter audio clip."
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
        let _ = diagnostics
            .join()
            .map_err(|_| "Speech diagnostic reader failed.")??;
        if !status.success() {
            return Err(
                "Local transcription failed. Check the speech pack and audio source.".into(),
            );
        }
        Ok(bytes)
    })
}
fn aligned_words(bytes: &[u8], offset: u64, end: u64, ticks: u32) -> Result<Vec<Word>, String> {
    if ticks == 0 || end <= offset {
        return Err("Invalid transcription timebase.".into());
    }
    let result: Recognition =
        serde_json::from_slice(bytes).map_err(|_| "Invalid local transcription result.")?;
    if result.tokens.len() != result.timestamps.len() || result.tokens.len() > 10000 {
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
    for (token, time) in result.tokens.iter().zip(&result.timestamps) {
        if !time.is_finite()
            || *time < previous
            || *time < 0.0
            || *time >= duration
            || token.is_empty()
            || token.chars().any(char::is_control)
            || token.starts_with('<')
        {
            return Err("Invalid speech token or timestamp. Existing captions were kept.".into());
        }
        previous = *time;
        let normalized = token.replace('▁', " ");
        let starts_word = normalized.starts_with(' ');
        let text = normalized.trim();
        if text.is_empty() {
            continue;
        }
        if starts_word || groups.is_empty() {
            groups.push((text.into(), *time, *time));
        } else if let Some(last) = groups.last_mut() {
            last.0.push_str(text);
            last.2 = *time;
        }
    }
    let mut words = Vec::new();
    for (i, (text, start, last_token)) in groups.iter().enumerate() {
        // This model reports token onsets, not measured word offsets. Estimate
        // ends using one 80ms subsampled frame, capped at the next word and EOF.
        // Never stretch a caption across the following silence.
        let next = groups.get(i + 1).map_or(duration, |g| g.1);
        let finish = (last_token + 0.08).min(next).min(duration);
        let a = offset + (*start * f64::from(ticks)).round() as u64;
        let b = (offset + (finish * f64::from(ticks)).round() as u64).min(end);
        if b <= a {
            return Err("The speech engine returned indistinguishable word boundaries. Review a shorter clip.".into());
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
        assert!(synth
            .generate(
                "Hello",
                &scratch.path().join("canceled.wav"),
                &AtomicBool::new(true)
            )
            .unwrap_err()
            .contains("canceled"));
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
        assert!(words.iter().any(|w| w.text == "AFTER"), "{words:?}");
        assert!(words.windows(2).all(|w| w[0].end <= w[1].start));
        assert!(words.last().unwrap().end <= duration);
        assert!(recognizer
            .transcribe(&wav, 0, duration, 1_000_000, &AtomicBool::new(true))
            .unwrap_err()
            .contains("canceled"));
    }
    #[test]
    fn subwords_use_reported_onsets_without_filling_silence() {
        let json =
            r#"{"text":"HELLO WORLD","tokens":["▁HE","LLO","▁WORLD"],"timestamps":[0.2,0.4,1.8]}"#;
        let words = aligned_words(json.as_bytes(), 5_000_000, 8_000_000, 1_000_000).unwrap();
        assert_eq!(
            words,
            vec![
                Word {
                    text: "HELLO".into(),
                    start: 5_200_000,
                    end: 5_480_000
                },
                Word {
                    text: "WORLD".into(),
                    start: 6_800_000,
                    end: 6_880_000
                }
            ]
        );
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
        assert!(aligned_words(
            br#"{"text":"","tokens":[],"timestamps":[]}"#,
            0,
            2_000_000,
            1_000_000
        )
        .unwrap()
        .is_empty());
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
            "version":1,"engine":"sherpa-onnx-1.13.8","model":"zipformer-en-2023-06-26-int8","files":files,
        })).unwrap()).unwrap();
        assert!(Recognizer::open(fixture.path().to_path_buf()).is_ok());
        std::fs::write(fixture.path().join(&paths[0]), b"corrupted").unwrap();
        assert!(Recognizer::open(fixture.path().to_path_buf())
            .err()
            .unwrap()
            .contains("integrity check"));
    }
}
