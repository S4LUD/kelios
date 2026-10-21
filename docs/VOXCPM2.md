# Optional offline VoxCPM2 engine

## Implemented integration

Kokoro remains the default and keeps its eleven English voices and instant
recorded samples. Models/runtimes are downloaded on demand; the small preview
samples stay bundled. VoxCPM2 is a separate option in Create voiceover.
See [offline packs](OFFLINE_PACKS.md) for downloads, progress and upgrades.
See [long-script generation](VOXCPM2_LONGFORM.md) for section planning, the
activity-based watchdog, exact-request retries, progress and remaining limits.
No existing project schema or saved voice settings are changed.

VoxCPM2 modes:

- Narration: infer language and expression from the script. No language tag.
- Voice Design: prepend a natural-language voice description using upstream's
  parenthesized instruction syntax. Description is separate from the script.
- Controllable Cloning: an authorized local reference and optional style text.
- Ultimate Cloning: reference audio plus its exact transcript, passed to both
  the reference and continuation-conditioning inputs. Do not put the new script
  in the reference-transcript field.

Output is required to be native 48,000 Hz PCM16. Reference audio is decoded to
mono 16,000 Hz PCM16, not resampled on output. The worker loads the model once
per generation job and processes all requested captions with that instance.
Existing selected-caption versus whole-caption-track routing remains intact.
Generated audio uses the existing guarded, undoable project publication path.
Caption fitting still has its existing maximum 20% speed-up rule: a caption
whose speech cannot fit fails without publishing a partial set of audio clips.

The code supports upstream's 30 languages, including Tagalog. Language coverage
is not a guarantee of pronunciation, emotion, mixed-language or cloning quality.
Upstream acknowledges variability and long-input instability; users must review
the generated result. Narration without a reference does not guarantee a fixed
speaker identity across independently generated clips.

## Privacy and trust

Reference picker accepts 1–30 seconds of local audio, up to 100 MB. Only native
code can select a path; the UI receives an opaque temporary ID and filename.
Changing references resets consent and the reference transcript. References
are not embedded in project manifests and are removed when the dialog closes
or their last in-flight job finishes. A crash may leave OS-temporary files;
this is not secure erasure. No saved voice-profile feature is included.

Cloning requires an explicit ownership/permission confirmation. That checkbox
cannot verify real-world permission. Do not impersonate people or create fraud.

Generation uses local model paths, offline environment flags, no denoiser or
network-backed text normalizer, and a worker network-connect guard. It is not a
network sandbox against arbitrary malicious executable code. **Only install a
trusted Kelios voice pack**. The manifest hashes detect corruption; they are
not a publisher signature. Distribution must be authenticated/signed externally.
The native implementation additionally pins the model checksums in code.

## Pack preparation (not automatically executed)

The model is approximately 4.96 GB before the Python/PyTorch runtime. Do not
embed it in the normal Windows NSIS installer. Distribute it separately for
the user's platform and architecture; allow additional disk space for staging.

Pinned inputs are in `scripts/voxcpm-model.lock.json`:

- Model: `openbmb/VoxCPM2`, revision
  `32279effe8c19989596f05d353d1447f51d9e915`.
- Upstream implementation revision:
  `cce58a5b59303c9bd63d12f23afe6a49a4a80c59`.
- Source: <https://github.com/OpenBMB/VoxCPM>.
- Model card: <https://huggingface.co/openbmb/VoxCPM2>.

On the target operating system, prepare a dedicated Python environment with
PyTorch/torchaudio appropriate for its accelerator, PyInstaller and the pinned
VoxCPM Git revision. Download the locked model snapshot ahead of packaging.
Do not run this against the user's global Python environment. Transitive Python
dependencies still need a qualified, hash-locked wheelhouse for reproducible
release production; the builder records the installed environment for audit but
does not claim to create that wheelhouse.

For the tested Windows x64 CPU / Python 3.13 profile, exact dependency versions
and official wheel hashes are now in
`scripts/voxcpm-runtime-windows-cpu.requirements.txt`. Install that profile with
`pip install --require-hashes --no-deps -r ...`, then install the pinned VoxCPM
Git revision with `--no-deps`. This is an inference-only environment: upstream's
optional training UI, denoiser and network-backed text-normalization dependencies
are deliberately not installed or used. `pip check` against upstream's broader
package metadata will consequently list those unused optional-path requirements.
It is not a qualified profile for other platforms or Python versions.

The builder verifies that the frozen entry bytecode matches current worker
source, collects dependency notices, and omits build-only C++ headers and static
linker archives from the inference pack. Those files are not needed with
`torch.compile` disabled. It does not modify the source Python environment.

```powershell
python scripts/prepare-voxcpm-pack.py --python C:\path\to\dedicated\Scripts\python.exe --model C:\path\to\pinned-model --destination C:\path\to\new-voxcpm2-pack
```

The builder verifies every model file against the checked-in hashes, verifies
the upstream Git revision through pip provenance, freezes a platform-local
sidecar, writes an integrity manifest and preserves the existing installer.
It never downloads models or dependencies and refuses existing destinations.

In Kelios select VoxCPM2 and use **Download and install**, or choose
**Import existing pack…** and select the trusted
prepared folder. Installation copies only listed files into a temporary sibling,
revalidates the staged copy, then publishes it by rename. A failed copy does
not activate a partial pack. Existing installed packs are not overwritten.
Installed location: the application data directory, `voice-packs/voxcpm2`
(Windows normally `%APPDATA%\com.s4lud.kelios\voice-packs\voxcpm2`).
Developer-only fallback: `src-tauri/resources/voxcpm2` with a valid `bundle.json`.
The default placeholder is not an installed pack and generation stays disabled.

The native runner validates platform, architecture, model version and checksums;
uses a fixed executable path; keeps text and file paths out of diagnostics; and
has existing cancellation/deadline enforcement. It does not fall back to Kokoro
if the pack is absent, corrupt, out of memory, or inference fails.

## Local pack validation — 2026-10-20 (Asia/Manila)

Prepared a standalone Windows x64 **CPU** pack at
`target/voxcpm/pack-windows-x64-cpu` (approximately 5.7 GB). The model revision
and every locked model file were verified. The frozen worker's embedded entry
bytecode was compared with current source before testing. The manifest is below
the native 2 MiB limit after excluding build-only headers/static libraries.
Dependency notices, source provenance and the tested hash-locked runtime profile
are included in the pack. The pack has not been published or signed.

Test machine: Windows 11, Ryzen 7 5700G (AVX2), approximately 28 GiB usable RAM,
GTX 1660 Ti 6 GiB. This GPU is not used by this CPU-only pack. The worker selects
CPU when native CUDA BF16 or the standard GPU memory budget is unavailable.
CPU construction uses an adapter to the pinned upstream dtype helper to keep
parameters, configuration and KV caches consistently FP32 without editing the
verified model files. The helper is restored immediately after construction.
CUDA retains the checkpoint precision; MPS keeps upstream's own precision policy.

Real synthesis passed with both the dedicated Python environment and the
standalone executable. The final standalone run used FP32 in all four modes:

| Mode | Output duration | Cold process time |
| --- | ---: | ---: |
| Tagalog narration | 2.72 s | 76.824 s |
| English voice design | 2.08 s | 62.967 s |
| Controllable cloning | 1.44 s | 44.706 s |
| Ultimate cloning + transcript | 1.76 s | 50.367 s |

All outputs were non-silent mono PCM16 at 48,000 Hz, with finite sample values.
These are local cold-start smoke measurements, not controlled benchmarks or
real-time performance claims. The cloning reference was generated synthetic
narration, resampled to mono 16 kHz for the final standalone test; no personal
recording was accessed or cloned. The application uses its existing FFmpeg
reference decoder instead of this test-fixture preparation path.

The worker had an observed working set of roughly 11 GiB and about 16 GiB of
committed memory during a standalone CPU run. Treat CPU mode as slow and
memory-intensive, not a replacement for lightweight Kokoro. Windows may expand
its system-managed pagefile under this load; no pagefile settings were changed.

Artifacts and full machine-readable results:

- `target/voxcpm/live-python-01/report.json` (initial baseline, mixed BF16/FP32).
- `target/voxcpm/live-frozen-01/report.json` (final standalone, all FP32).
- Each report folder contains per-mode `voice-0.wav`, request and worker log.
- `scripts/test-voxcpm-live.py` reproduces actual synthesis tests.
- Seven mocked-worker and four pack-builder regression tests also passed.

This proves executable inference for these inputs, not accurate pronunciation,
emotional fidelity, identity similarity, all 30 languages, or editor-release
integration. Human listening review and the remaining acceptance cases below
are still necessary. No Kelios release installer was rebuilt or app restarted.

## Release qualification still required

Do not label this integration production-qualified until a real frozen pack is
built and all of these have been demonstrated on release binaries:

- Actual offline inference with network blocked, including first launch.
- All four modes, Tagalog, English and Taglish samples, and 48 kHz output.
- Exact transcript input and a permitted reference for Ultimate Cloning.
- Selected caption 2 without generating caption 1; all-caption generation.
- Caption time fitting, short-caption rejection, unchanged audio/captions on
  failures, cancellation, undo/redo, changed projects and stale revisions.
- Missing/corrupt/wrong-platform packs, interrupted installation, disk full,
  output errors, GPU OOM, CPU-only fallback, timeout and closing during a picker.
- Reference cleanup after completion, cancel, dialog close and app shutdown.
- Windows CUDA/CPU and macOS Apple Silicon native runtime qualification.
- Cold/warm loading time, memory and disk use on supported minimum hardware.
- Frozen dependency discovery, transitive license notices, pinned wheelhouse,
  distribution signing and upgrade/replacement UX.

The upstream standard configuration lists approximately 8 GB VRAM. Actual
performance must be measured on target hardware; GPU acceleration and emotional
accuracy are not promised on every machine. Local source/contract tests are not
substitutes for this acceptance matrix.
# Installation progress and ownership

Local import runs as one app-wide native job, not a request owned by the
voiceover dialog. The slot is reserved before opening the native folder picker;
additional requests attach to that job instead of copying another 5.7 GB pack.
Closing the dialog or selecting another engine does not cancel installation.
The editor has a non-modal installation notice; reopen voiceover for controls.

The internal commands are:

- `install_editor_voxcpm_pack`: trusted editor + Creator Tools access; returns
  `true` when the job is accepted/already running/already installed, not when a
  new installation has necessarily finished. Picker cancellation is reflected
  in status, not in this acknowledgement.
- `get_editor_voxcpm_install_status`: trusted editor; returns `state`,
  `completed`/`total` bytes, `elapsed_seconds`, and optional `error`. Phases:
  `idle`, `choosing`, `preparing`, `copying`, `finishing`, then `ready`, `failed`,
  or `canceled`. A published installation takes precedence over stale errors.
- `cancel_editor_voxcpm_install`: trusted editor; requests cancellation of the
  active job. Copying checks it every 256 KiB. The OS folder picker must still
  be closed by its user if cancellation is requested while it is open.

Import validates the pinned model inventory and canonical source paths, hashes
the actual bytes written while copying into a private staging directory, and
syncs files before atomic publication. It does not reread the whole source and
destination for redundant hashing. Corruption, cancellation or a write error
removes staging and cannot activate a partial pack or replace an existing pack.
Source packs and model weights are not changed. The development profile also
optimizes SHA-256, without disabling integrity validation.

Tests cover duplicate job reservation, byte-count progress, corruption,
cancellation between chunks, staging cleanup, no overwrite and atomic publication
with small real files. `installed_pack_integrity` is an opt-in read-only test
against `KELIOS_TEST_VOX_PACK`; it does not install, infer or change the pack.
