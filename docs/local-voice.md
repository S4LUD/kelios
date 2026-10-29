# Offline English voice generation

The voice worker is sherpa-onnx 1.13.8, run as a separate process; Kelios does
not link this GPL-containing worker into its executable. English synthesis
uses the pinned Kokoro English v0.19 model, its 11 bundled speaker profiles,
and the packaged eSpeak English phonemizer. Packs install explicitly; synthesis
does not download anything.
Voice choices include American/British male/female speakers. The default is
Bella. The dialog has no speaking-speed control: creation starts at normal
speed and caption-based speech is fitted to its caption window as described
below. Advanced native callers retain the validated 0.75–1.5x option for
compatibility, but the current editor always sends 100 percent.
Each voice has one pre-generated normal-speed sample under assets/voice-previews.
These small WAVs are compiled as frontend assets, load through the ordinary
local asset path, and play directly. Previewing never starts a speech worker,
hashes/loads model weights, adds audio to a project, or replaces clips.
The shared player stops the old sample when the voice changes, the dialog
closes, or creation starts. Other samples and the main preview are paused when
a sample starts so users can audition a voice without mixed playback.
Regenerate samples explicitly with scripts/prepare-voice-previews.ps1 after
preparing the verified voice pack. Review and commit the WAVs and manifest.json
together. The manifest records each speaker, sample text, normal speed and
SHA-256; test-voiceover-options.mjs checks every packaged sample. Samples are
not regenerated on application startup or when a user chooses a voice.
Create a voice from Audio → Create voiceover. When captions exist, caption
mode is the default. It creates one voice clip per caption at that caption's
start and end and publishes the completed voice clips together. Shorter speech
keeps its natural speed and is padded to the caption duration. Longer speech
uses the exact required pitch-preserving tempo increase, at most 1.2x (20%),
rather than rounding to a fixed rate or borrowing a gap. Caption text and timing
remain unchanged. If a line needs more acceleration,
creation stops without publishing partial clips and reports the caption number,
required speech duration and caption length, asking to extend that caption or
shorten its text.
Regeneration replaces only the explicitly tracked generated clips, preserving
other audio even when it shares their lane. Original assets remain for Undo.
Caption text/timing changes after creation require explicit regeneration.
Write text instead switches to a standalone voice clip at the playhead.
Generated audio uses the common
audio timeline controls for movement, trimming, splitting, duplication,
volume and fades. Standalone text voice keeps its natural speech duration.

Ordinary digits are handled by the local phonemizer without changing caption
text. Names, dates, acronyms and ambiguous numbers still need review. No voice
cloning is performed. Emotion presets are not supported by this model; speed
and voice identity are not presented as emotions. The known emotion-enabled
VITS Rasa model targets Indian languages and was not qualified for English.
Model provenance: https://github.com/k2-fsa/sherpa-onnx/releases/tag/tts-models
Speaker mapping and samples:
https://k2-fsa.github.io/sherpa/onnx/tts/pretrained_models/kokoro.html#kokoro-en-v0-19-english-11-speakers
Original weights: https://huggingface.co/hexgrad/Kokoro-82M
The archive and individual weights are SHA-256 pinned in local-voice.lock.json.
On Windows, the voice pack root is resolved with a legacy-compatible canonical
path before validation and worker launch. Tauri normally returns a `\\?\` path;
eSpeak's internal forward-slash joins cannot use that form. A regression test
generates the actual preview sentence from a Tauri-style canonical resource
directory. Worker failures/cancellation/timeouts use voice-specific messages,
not the recognition worker's transcription errors.

The full voice runtime contains GPL-3.0 eSpeak components. This worker and
its GPL-containing libraries are distributed under GPL-3.0 terms. Their
original copyright notices and applicable licenses remain in the included
complete upstream source archives. No upstream source is modified here.
The model archive includes its separate Apache-2.0 license, retained verbatim
in licenses/Kokoro-LICENSE.txt. Upstream notices and GPL source delivery remain
mandatory; the model license does not change the phonemizer's licensing.

## Native voice command contract

These commands are local Tauri IPC, not HTTP endpoints. No Postman workspace,
HTTP mock or network provider is needed for their qualification.

`begin_editor_narration` retains its existing text, startTicks, captionTrackId
and required expectedRevision arguments. New optional arguments:

- `voice`: `{ "voice_id": "af_bella", "speed_percent": 100 }`. Omission uses
  Bella at normal speed. Only the 11 catalog IDs and speeds 75–150 are valid;
  unknown option fields, arbitrary speaker IDs and emotion inputs are rejected.
- `preview`: legacy compatibility boolean, default false. True uses a fixed English sample, ignores
  caption/script inputs, and creates a temporary preview-only job.

All begin calls require a trusted editor window and a current project revision.
Application features are free; no paid entitlement is required. Generation is asynchronous, cancelable and bounded
by the existing worker deadline. `get_editor_narration_status` and
`cancel_editor_narration` keep their existing requestId contracts.

The current editor does not call the legacy preview IPC workflow.
`get_editor_narration_preview({requestId})` remains available for compatibility
and returns a base64 WAV only for a ready,
uncanceled preview job owned by the current project/revision. The payload is
bounded to 4 MiB. It rejects ordinary generation jobs and stale/unknown IDs.
`apply_editor_narration` rejects preview jobs. Ordinary jobs preserve their
existing atomic publication, revision checking, original audio and undo behavior.

Example options: George at 0.85x is
`{"voice_id":"bm_george","speed_percent":85}`. An unavailable voice or speed
returns an error without starting a job. After cancel or a project edit, a
preview must be regenerated. Caption-based creation respects the requested
synthesis speed as its starting point, with at most 20% extra tempo compression
when needed. Audio start and duration
must exactly match the corresponding caption, even when a following gap is free.
An overlong line fails the entire job before any timeline publication; existing
voiceover clips, captions and microphone audio remain intact.

Every copy of the voice worker must include resources/voice/licenses and
resources/voice/sources; do not distribute just the executable/DLLs.
Preparation downloads and verifies the complete source archives, including
the exact eSpeak/piper forks and other native dependencies selected by the
pinned sherpa-onnx CMake configuration. ONNX Runtime source is included too.
These archives enlarge the optional pack; they are not loaded for inference.

## Building the worker from its accompanying source

Use Windows x64 with Visual Studio 2022 C++ tools, CMake and Ninja. Unpack
the sherpa-onnx source archive and dependency archives. The upstream CMake
files accept their pinned archives in the source/build directory; preserve
the upstream archive basenames from their cmake/*.cmake files when placing
local copies. Configure the Release shared-library build with the static
MSVC runtime (MT), TTS enabled, and tests/Python disabled:

    cmake -S sherpa-onnx -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=ON -DSHERPA_ONNX_ENABLE_TTS=ON -DSHERPA_ONNX_ENABLE_PYTHON=OFF -DSHERPA_ONNX_ENABLE_TESTS=OFF -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded
    cmake --build build --config Release

The full upstream source includes the release workflow and platform-specific
build scripts. These instructions describe rebuilding compatible source;
byte-for-byte reproduction of the upstream prebuilt runtime has not been
qualified. Rebuilt binaries must be requalified and assigned their own hashes.

The worker's GPL terms do not grant a license to unrelated Kelios code.
Separate-process architecture is not a substitute for distribution review:
installer signing and final legal/release approval remain separate gates.
