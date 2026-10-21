# Local English captions

## Standalone voiceover export

Generated audio clips expose **Export voiceover…** in their right-click menu.
The selected clip exports as a zero-based mono PCM16, 48kHz WAV, with source
trims, tempo, gain, fades, clip mute and track mute applied. Timeline position
does not add leading silence. This is not a full-track mix or raw-source copy.

Native IPC: `export_editor_voice_clip({clipId, expectedRevision})` requires a
trusted editor and CreatorTools access, verifies the current revision and a
generated audio asset, and snapshots the source before opening the save picker.
Only one picker/export is allowed at a time. Success returns
`{canceled:false,destination:"...wav"}`; cancel returns
`{canceled:true,destination:null}` inside the standard non-null OpResult data
object. No project mutation or history entry is created. Destination paths come
only from the native picker; project-owned media and active recordings are
protected. Output is staged beside the chosen destination and atomically
published after rendering, preserving existing exports on render/write failure.
No network API or service is involved.

Main-track still images now expose a selected right-edge duration handle.
Extending it can exceed the imported image's initial duration and the old
project end; following main video clips ripple, and recorded sidecars resync.
Independent imported audio/captions retain their existing absolute timing.
Undo/redo uses the existing atomic project-edit history. Independent media
images also expose edge handles, bounded by neighboring clips.

Qualification includes actual FFmpeg WAV sample/fade/mute checks, a rendered
extended-image frame/duration check, and durable image resize undo/redo tests.
Live desktop pointer gestures and the native save picker still require visual
verification; no application installer is rebuilt by these tests.

Automatic captions use the packaged sherpa-onnx 1.13.8 Windows x64
speech-recognition-only runtime, English Parakeet-TDT 0.6B v2 int8 ONNX
export, and Silero VAD. The model consumes the original, unenhanced audio. Captions have no cloud provider,
API key, upload approval or inference charges. Pro authorization remains
unchanged (CreatorTools), independent of AI provider configuration.

## Preparing an installer

Run from the repository root using PowerShell 7:

    pwsh -NoProfile -File scripts/prepare-local-speech.ps1
    pwsh -NoProfile -File scripts/prepare-local-voice.ps1
    cargo test --locked -p kelios --lib local_speech::tests:: -- --include-ignored --skip user_recording_reports_quality_and_preserves_speech_timing

The qualified test filter intentionally includes only `local_speech::tests::`.
Do not broaden it to `local_speech` with `--include-ignored`: pack-download,
HTTP-simulation and VoxCPM2 acceptance tests require their own explicit setup.
Their non-ignored unit tests still run in `cargo test --workspace --locked`.

The preparation step downloads fixed releases/revisions and checks SHA-256
against scripts/local-speech.lock.json. Generated runtime DLLs, the English
model, upstream test audio and notices are gitignored deployment artifacts.
The application downloads this pack on demand; `resources/speech` remains a
development/test preparation location, not a bundled installer resource.
See [offline packs](OFFLINE_PACKS.md). Windows custom-protocol builds
fail if the speech pack has not been prepared. Installed caption generation
never downloads a model or sends audio over the network. Other platforms
return an explicit unsupported-platform error; they do not fall back to cloud.

The runtime uses CPU inference with at most four worker threads, bounded
25-second source windows, up to two seconds of original context per side,
and serial jobs. Inference runs in a hidden child
process off the UI thread, with bounded output, a per-chunk deadline and
cancellation that terminates/reaps the child. Temporary audio is removed when
the chunk completes, fails or is canceled. A process crash or OS power loss
can leave a temporary directory; there is no claim of crash-proof erasure.
Project revision checks prevent stale captions being applied. Applying is
reviewed, undoable and does not modify media.

## Timing and recognition limitations

Silero detects speech spans before recognition. Each span keeps its original
sample offset and gets 120 ms of decoding context on each side. Pauses are
never removed from the project clock. Recognition input is bounded to 29
seconds. Boundary words belong to the source window containing their midpoint,
so the two-second overlapping context is not published twice.

Parakeet supplies token starts and durations. Whitespace-only boundary tokens
must separate words; punctuation attaches to the preceding word without
extending its audible duration. Word ends use reported durations, bounded by
the next word, speech region, and source EOF: there is no fixed 80 ms estimate.
These are model-predicted boundaries, not forced alignment or guaranteed
human accuracy. Existing edited clip source offsets and speed map the result
onto the project clock.

Recognition quality must be checked on real recordings, independently of
build/schema tests. The ONNX CPU export is not the same execution path as the
NVIDIA NeMo/GPU demo; parity is not assumed. The supplied 2026-10-14 sample
has improved numbers and speech placement, but still has recognition errors.
Do not report perfect wording or demo-equivalent accuracy from unit tests.
The higher-precision ONNX export was also evaluated and did not resolve this
sample's word errors; shipping it would increase size without proven benefit.

The ignored user-sample regression reads KELIOS_CAPTION_TEST_WAV locally;
the private recording is not committed, uploaded, or downloaded by CI.
Set KELIOS_CAPTION_EXPECTED_TEXT to report measured word error rate against
the known reference. The default threshold is exact matching (0.0);
KELIOS_CAPTION_MAX_WER sets an explicit tolerance for a test corpus.
The supplied sample passes a 0.35 tolerance, not exact matching. This is
sample-specific evidence, not a general accuracy claim. Set
KELIOS_CAPTION_MIN_START to reject captions before an annotated speech onset.
Cancellation, invalid timestamps, and empty speech never replace existing
captions. One failed speech region fails the complete job rather than
publishing a partial transcript.

## Distribution notices and provenance

The engine is Apache-2.0, Parakeet weights are CC-BY-4.0, and Silero VAD
is MIT. NVIDIA attribution, model card, CC-BY-4.0 legal text and Silero notice
are shipped with the runtime. This distribution converts the model to ONNX
and int8; the conversion is attributed to csukuangfj/sherpa-onnx. The pack includes ONNX Runtime's MIT license
and third-party notices, plus licenses for the pinned native dependencies
(Kaldi feature extraction/decoder, Kaldifst/OpenFst, simple-sentencepiece,
KISS FFT, JSON, hierarchical clustering and Eigen).
Keep the corresponding sources available at the immutable upstream URLs in
the lock file and retain notices in every distribution. Full source archives
for native dependencies can be obtained from:

- https://github.com/k2-fsa/sherpa-onnx/archive/refs/tags/v1.13.8.tar.gz
- https://github.com/microsoft/onnxruntime/archive/refs/tags/v1.28.2.tar.gz
- https://github.com/csukuangfj/kaldi-native-fbank/archive/refs/tags/v1.22.3.tar.gz
- https://github.com/k2-fsa/kaldi-decoder/archive/refs/tags/v0.3.0.tar.gz
- https://github.com/k2-fsa/kaldifst/archive/refs/tags/v1.8.0.tar.gz
- https://github.com/csukuangfj/openfst/archive/refs/tags/v1.8.5-2026-04-10.tar.gz
- https://github.com/pkufool/simple-sentencepiece/archive/refs/tags/v0.7.tar.gz
- https://github.com/mborgerding/kissfft/archive/febd4caeed32e33ad8b2e0bb5ea77542c40f18ec.zip
- https://github.com/nlohmann/json/archive/refs/tags/v3.12.0.tar.gz
- https://github.com/csukuangfj/hclust-cpp/archive/refs/tags/2026-02-25.tar.gz
- https://gitlab.com/libeigen/eigen/-/archive/3.4.0/eigen-3.4.0.tar.gz

This source-information document ships with the pack. Eigen uses MPL-2.0;
review its source-availability obligations alongside the packaged notices.
Signing and installer qualification are separate from checksum verification.

Sources:

- https://github.com/k2-fsa/sherpa-onnx/releases/tag/v1.13.8
- https://huggingface.co/nvidia/parakeet-tdt-0.6b-v2
- https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8
- https://github.com/snakers4/silero-vad
- https://github.com/k2-fsa/sherpa-onnx/blob/v1.13.8/sherpa-onnx/csrc/sherpa-onnx-offline.cc
- https://github.com/k2-fsa/sherpa-onnx/blob/v1.13.8/sherpa-onnx/csrc/offline-recognizer-transducer-nemo-impl.h

## Voice generation

The caption bundle contains no TTS/eSpeak component. Voice creation has its
own English model, runtime and accompanying source archives; see
local-voice.md. Audio → Create voiceover accepts text or existing captions,
then adds caption-aligned clips, or an editable clip at the playhead in
freeform-text mode.
Caption text/timing edits never regenerate speech implicitly.

Captions are displayed as timed clips. Drag moves a caption; edge handles
change its duration. The simple edit dialog contains Text, Start and End.
Caption-only timing edits are undoable and cannot alter source media.

Microphone transcription follows original_audio_assets to untouched source
audio, not the cleaned playback asset. Older microphone-clean.wav recordings
use their retained microphone.wav sidecar. Enhancement records source
provenance for future caption jobs. Decoding resamples the original to 16kHz
mono; this format conversion does not apply noise suppression or voice effects.
