# Offline English voice generation

The voice worker is sherpa-onnx 1.13.8, run as a separate process; Kelios does
not link this GPL-containing worker into its executable. English synthesis
uses the pinned VITS LJSpeech int8 model and pronunciation lexicon.
Create a voice from Audio → Create voiceover. When captions exist, caption
mode is the default. It creates one voice clip per caption at that caption's
start/end, preserves gaps, and publishes the completed voice clips together.
Shorter speech retains natural speed and is padded with silence; longer speech
is sped up without pitch changes, up to 2x. If a line cannot fit, creation stops
without publishing partial clips and asks for more time or shorter text.
Regeneration replaces only the explicitly tracked generated clips, preserving
other audio even when it shares their lane. Original assets remain for Undo.
Caption text/timing changes after creation require explicit regeneration.
Write text instead switches to a standalone voice clip at the playhead.
Generated audio uses the common
audio timeline controls for movement, trimming, splitting, duplication,
volume and fades. Standalone text voice keeps its natural speech duration.

This dictionary-based English voice rejects unknown words rather than
silently omitting them. Spell numbers as words; unusual names may need a
different spelling. No voice cloning is performed.
Model provenance: https://huggingface.co/csukuangfj/vits-ljs/tree/7ac337c834f318e45a34037cb3371cc3929187ff

The full voice runtime contains GPL-3.0 eSpeak components. This worker and
its GPL-containing libraries are distributed under GPL-3.0 terms. Their
original copyright notices and applicable licenses remain in the included
complete upstream source archives. No upstream source is modified here.
The model is separately Apache-2.0 licensed according to its model card.
Retain the original CMU pronunciation lexicon attribution and upstream notices.

Every copy of the voice worker must include resources/voice/licenses and
resources/voice/sources; do not distribute just the executable/DLLs.
Preparation downloads and verifies the complete source archives, including
the exact eSpeak/piper forks and other native dependencies selected by the
pinned sherpa-onnx CMake configuration. ONNX Runtime source is included too.
These archives enlarge the installer; they are not loaded for inference.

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
