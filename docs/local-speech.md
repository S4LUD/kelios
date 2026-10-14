# Local English captions

Automatic captions use the packaged sherpa-onnx 1.13.8 Windows x64
speech-recognition-only runtime and the int8 English Zipformer model from
csukuangfj/sherpa-onnx-zipformer-en-2023-06-26. Captions have no cloud provider,
API key, upload approval or inference charges. Pro authorization remains
unchanged (CreatorTools), independent of AI provider configuration.

## Preparing an installer

Run from the repository root using PowerShell 7:

    pwsh -NoProfile -File scripts/prepare-local-speech.ps1
    cargo test -p kelios --lib local_speech -- --include-ignored

The preparation step downloads fixed releases/revisions and checks SHA-256
against scripts/local-speech.lock.json. Generated runtime DLLs, the English
model, upstream test audio and notices are gitignored deployment artifacts.
Tauri bundles resources/speech recursively. Windows custom-protocol builds
fail if the speech pack has not been prepared. Installed caption generation
never downloads a model or sends audio over the network. Other platforms
return an explicit unsupported-platform error; they do not fall back to cloud.

The runtime uses CPU inference with at most four worker threads, bounded
120-second source chunks and serial jobs. Inference runs in a hidden child
process off the UI thread, with bounded output, a per-chunk deadline and
cancellation that terminates/reaps the child. Temporary audio is removed when
the chunk completes, fails or is canceled. A process crash or OS power loss
can leave a temporary directory; there is no claim of crash-proof erasure.
Project revision checks prevent stale captions being applied. Applying is
reviewed, undoable and does not modify media.

## Timing and recognition limitations

Word starts come from model-reported token timestamps. SentencePiece subwords
are grouped into words. This Zipformer model does not measure word ends:
ends are estimated using one 80ms subsampled frame after the final token,
bounded by the next word and decoded audio end. These are not forced-aligned
or human-verified timestamps. Review wording and timing before export.
The selected English model produces uppercase text and no automatic
punctuation. Silence does not overwrite existing captions.

## Distribution notices and provenance

Engine and model are Apache-2.0; model provenance and the pinned model card
are shipped with the runtime. The pack includes ONNX Runtime's MIT license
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
- https://huggingface.co/csukuangfj/sherpa-onnx-zipformer-en-2023-06-26
- https://github.com/k2-fsa/sherpa-onnx/blob/v1.13.8/sherpa-onnx/csrc/sherpa-onnx-offline.cc
- https://github.com/k2-fsa/sherpa-onnx/blob/v1.13.8/sherpa-onnx/csrc/offline-recognizer-transducer-impl.h

## Voice generation

The caption bundle contains no TTS/eSpeak component. Voice creation has its
own English model, runtime and accompanying source archives; see
local-voice.md. Audio → Create voiceover accepts text or existing captions,
then adds the created voice at the playhead as an editable audio clip.
Caption text/timing edits never regenerate speech implicitly.

Captions are displayed as timed clips. Drag moves a caption; edge handles
change its duration. The simple edit dialog contains Text, Start and End.
Caption-only timing edits are undoable and cannot alter source media.

Microphone transcription follows original_audio_assets to untouched source
audio, not the cleaned playback asset. Older microphone-clean.wav recordings
use their retained microphone.wav sidecar. Enhancement records source
provenance for future caption jobs. Decoding resamples the original to 16kHz
mono; this format conversion does not apply noise suppression or voice effects.
