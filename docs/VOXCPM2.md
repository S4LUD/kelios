# VoxCPM2 voice generation

Open **Create voiceover → Voice engine → VoxCPM2**. Kokoro remains the default
lightweight English engine. Models and runtimes install on demand; generation
then runs locally. Installation, storage and download recovery are documented
in [Offline packs](OFFLINE_PACKS.md).

## Modes and inputs

| Mode | Input |
| --- | --- |
| Narration | Script; language and delivery are inferred automatically. |
| Voice Design | Script and a natural-language voice description. |
| Controllable Cloning | Script, an authorized reference clip and optional delivery guidance. |
| Ultimate Cloning | Reference audio and its exact transcript, plus the new script. |

VoxCPM2 supports the upstream 30-language model, including Tagalog, Japanese,
Mandarin and Russian. No language tag is required. Language support does not
ensure pronunciation, speaker identity or emotional consistency on every input.
Narration without a reference can select a different voice between requests.

- Script: at most 4,000 Unicode characters; final clips are limited to 600 seconds.
- Voice description/delivery guidance: at most 500 characters, on one line,
  without tabs, control characters or parentheses.
- Reference: 1–30 seconds, at most 100 MB, converted locally to mono 16 kHz PCM16.
- Ultimate reference transcript: at most 4,000 characters; line breaks allowed.
  Enter the words spoken in the reference, not the new script.
- Output: native mono 48 kHz PCM16. No external output upsampler is used.

Generating from a caption targets that caption, or the selected caption track.
Speech can speed up by at most 20% to fit; an impossible fit fails without
publishing a partial set of clips. Existing audio is preserved.

## Story narration and timing guides

**Write text instead → Story narration** is on by default for written VoxCPM2
scripts. It produces one continuous audio clip at the original playhead position.
It does not automatically retime captions or media.

**Create captions** defaults on. When the project has no captions, it adds
sentence captions from the measured audio ranges; existing captions are kept.
This does not create word alignment or karaoke timing.

The model loads once. Sentence/newline passages are capped at 240 characters;
each uses the original voice reference and a fixed continuation cache built from
the first accepted passage through the pinned prompt-cache API. The story seed
stays fixed. Later synthetic passages never feed back into the reference, which
prevents a chain of accumulating artifacts. History stays bounded. Independent
narration uses native sections of at most 300 characters. Neither path promises
identical prosody or unlimited script length.

Delivery guidance prefixes the complete conditioning text once. Continuation
transcripts contain only spoken words; instructions are never added between
sentences or stored as spoken history. Failed length checks and excessive
clipping reject a passage before it can condition subsequent passages.

Story checkpoints contain PCM, a seed and JSON metadata. Exact failed requests
can resume completed passages in the same app session. Changing settings,
reference, script or project revision starts a fresh request. Device attempts
have separate checkpoints; Auto fallback restarts on CPU without splicing failed
GPU output into it. Cancellation or app exit abandons the job. Restored prompt
conditioning does not promise bit-identical inference across restarts/devices.

Sentence guides measure actual generated sample ranges, including pauses. They
are not forced-aligned word timestamps. Schema 32 stores them in
`narration_guides`, keyed by audio asset ID. Guides follow audio moves, trims,
splits, duplicates and speed changes; click a guide to seek and use magnetic
snapping to align media edges. Alt bypasses snapping. Guides are not exported.
The native application validates script coverage, contiguous ranges and PCM
sample counts before publishing audio and guides in one Undo transaction.

## Processing device and background jobs

Choose **Auto**, **CPU**, **GPU**, or **CPU + GPU**. Explicit GPU/hybrid choices
are never blocked by a VRAM estimate and never silently switch to CPU. The GPU
runtime currently supports Windows x64 with NVIDIA CUDA-compatible hardware and
a suitable driver; AMD/Intel acceleration has not been qualified.

Auto uses CPU without the GPU runtime or available CUDA. With CUDA it chooses
hybrid below 8 GiB currently free VRAM, otherwise GPU. This is a heuristic, not a
minimum requirement. Auto may restart once on CPU after a GPU failure; progress
shows the actual execution device. Explicit choices surface errors and offer CPU
retry. Device preferences are stored locally.

GPU uses native BF16 where supported and FP16 otherwise. **Lower VRAM usage**
defaults on: caches follow the request's context bound rather than always
reserving 8192 tokens, and AudioVAE decoding stays on CPU in FP32. Hybrid also
keeps the main language model/cache on CPU. Transfers can make hybrid slower;
system RAM and VRAM do not become one shared allocation pool. No quantized model
is included, and each assigned component still has to fit its device.

The CPU worker has used roughly 11 GiB RAM in local testing. Treat VoxCPM2 as a
large, potentially slow engine; use Kokoro for lightweight English narration.
The tested 6 GB GTX 1660 Ti can run FP16 GPU and hybrid paths, but that does not
qualify every script/card or guarantee a speedup.

Once the job starts, the dialog hides and a nonmodal indicator offers progress,
elapsed time, Details and Cancel. Editing, closing the dialog and leaving the
editor do not cancel generation. Open project reconnects to the job; Details
restores its script, engine, settings and original start position. Keep Kelios
running: jobs are not persisted across application termination.

Finished audio is added onto the latest project. Unrelated edits remain intact;
changed target captions or timebase prevent insertion and retain the audio for
retry. Another project cannot receive it. Only one job runs at a time, and a
finished unapplied job cannot be silently replaced. Windows worker ownership
stops background speech processes when Kelios exits.

## Privacy and pack maintenance

References use opaque native IDs, never project-embedded paths. They remain
private temporary files for the job and its retry, and are released on completion
or discard. Choosing a new reference resets consent/transcript. A crash can leave
OS temporary files; cleanup is not secure erasure. No saved voice-profile library
is included. Cloning requires confirmation that the user owns the voice or has
permission to use it.

Generation uses local paths, offline environment flags and a network-connect
guard. Install only trusted packs: their executable code is not sandboxed, and
manifest hashes detect corruption rather than replace publisher authentication.
Model checksums are pinned separately in native code.

Worker correction 2 requires `story_prompt_revision: 4`. Existing CPU/GPU packs
receive a pinned worker-only update of about 68 MB; model weights and dependency
binaries are verified and reused. Installation stages replacements separately
and restores the previous runtime if activation fails. Old generated audio must
be regenerated; a runtime update cannot repair instructions already spoken.

English word sync matches the ordered caption words across neighboring caption
boundaries, tolerates up to 250 ms boundary jitter, and treats punctuation such
as em dashes as word boundaries. Caption text is preserved. Missing, additional
or different speech rejects the batch with a caption-specific error; timestamps
are not fabricated. Progress counts 25-second source-audio chunks, not sentences.

Pinned model and code revisions live in `scripts/voxcpm-model.lock.json`.
Upstream sources: [VoxCPM](https://github.com/OpenBMB/VoxCPM) and the
[VoxCPM2 model](https://huggingface.co/openbmb/VoxCPM2).
The model is approximately 4.96 GB before runtime/storage overhead.

Use a dedicated Python 3.13 environment with the exact CPU or CUDA dependency
profile in `scripts/voxcpm-runtime-windows-{cpu,gpu}.requirements.txt`:
install with `pip install --require-hashes --no-deps -r <profile>`, then install
the pinned VoxCPM Git revision with `--no-deps`. Optional training, denoising and
network normalization dependencies are not part of this inference profile.

```powershell
python scripts/prepare-voxcpm-pack.py --python <dedicated-python> --model <pinned-model> --destination <new-pack-folder> --runtime-only
python scripts/package-voxcpm-runtime.py --pack <new-pack-folder> --output <new-runtime.tar.gz>
python scripts/split-voxcpm-runtime.py <new-runtime.tar.gz>
```

Omit `--runtime-only` to stage model files too. The builder never downloads,
refuses an existing destination, verifies model/code provenance and frozen worker
source, and includes dependency notices. Build-only headers/static libraries
are excluded; `torch.compile` is disabled. Runtime locks pin release hashes.
The CUDA runtime downloads in two verified parts and reuses existing weights.

Maintainer entry points: `test_voxcpm_worker.py`, `test_voxcpm_devices.py`,
`test_voxcpm_pack.py`, `test_story_worker.py`, and the opt-in real-speech
`test-voxcpm-live.py` / `test-story-live.py`. Native ignored tests exercise real
integrity, Auto fallback and cancellation; browser interaction coverage is in
`test-empty-project-opening.mjs`. Structural tests do not establish listening
quality, speaker similarity, all-language accuracy or installed-release parity.
