# Downloadable offline speech packs

Kokoro, English automatic captions, and VoxCPM2 are installed on demand instead
of shipping their models/runtimes in the application installer. Selecting a
missing engine shows **Download and install**; no network request is started
until the user presses it. Existing available bundled/development packs are
detected and reused. Eleven small Kokoro voice-preview clips remain bundled.

## User flow

1. Open Create voiceover or Automatic captions.
2. Select the engine, read its approximate download size, and press Download
   and install. Downloading Creator Tools resources requires the same access
   as generating speech/captions.
3. The dialog shows the current file, bytes, transfer speed and elapsed time.
   Each file has its own progress bar; this is not a percentage for the entire
   multi-file pack. Extraction and verification use indeterminate progress.
4. Close the dialog to continue editing. A non-modal editor notification shows
   activity. Reopen the dialog for detailed progress/cancellation.
5. Generation is enabled only after the installation is complete. Subsequent
   synthesis/transcription is offline, not a streaming or cloud service.

One native job is reserved across all engines before starting downloads or a
local-folder picker. Requests for that same engine attach to it; other engine
installations receive a clear busy error. Closing dialogs, changing tracks or
switching engines does not cancel the job. Cancel installation is explicit.

## Origins and integrity

- Kokoro: original pinned sherpa-onnx GitHub runtime/model/source archives from
  `scripts/local-voice.lock.json`, including GPL notices and corresponding
  sources. No model is mirrored into the Kelios downloads repository.
- Captions: original pinned sherpa-onnx runtime, Hugging Face Parakeet model,
  Silero VAD, and notices from `scripts/local-speech.lock.json`.
- VoxCPM2: original Hugging Face OpenBMB model revision from
  `scripts/voxcpm-model.lock.json`; only the Kelios-specific frozen worker,
  runtime, licenses, provenance and original pack manifest are in the public
  [runtime release](https://github.com/S4LUD/kelios-downloads/releases/tag/voxcpm2-runtime-v1).
  Its archive checksum/size are pinned in `scripts/voxcpm-runtime.lock.json`.
  This tested Windows runtime uses CPU PyTorch; it is not a CUDA pack.

The webview supplies a fixed pack ID, never a URL, executable, destination or
arbitrary request header. Production redirects must remain HTTPS and have a
bounded hop count. Connections, stalled reads and requests have timeouts;
cancellation races the HTTP operation with a 100 ms check interval. Transient
connection/read/server failures have at most three attempts with cancellable
backoff and a visible Retrying state. Permanent HTTP errors, invalid ranges,
integrity failures and rate limits are not blindly retried.

Files are streamed to content-hash cache keys and checked against compiled
SHA-256 identities before extraction. Range retries validate Content-Range and
fall back to replacing the partial file if the server returns a full 200.
Corrupt files are discarded; successful cache files are still rehashed before
reuse. Failed/canceled downloads retain partial cache files for Retry.

Extraction rejects traversal, absolute paths, links, duplicate names (including
Windows case collisions), excessive file counts and oversized archives. Only
selected runtime/model files enter the final speech pack. No downloaded setup
script, pip command, PowerShell script, or model installer is executed.

Installation takes place in a private staging directory on the destination
volume. Copies are chunked and cancellable, inventories are verified, and the
completed directory is renamed into place. Existing installations are not
overwritten. Cache files used by a successful installation are removed after
publication; source packs and project media are never removed or modified.
Application data is not a publisher signature: manually imported executable
packs must still come from a trusted source.

## Storage and upgrades

Under the app's roaming application-data directory (`com.s4lud.kelios`):

- `speech-packs/kokoro`
- `speech-packs/captions`
- `voice-packs/voxcpm2`
- `offline-download-cache` (partial/verified downloads pending installation)

Downloaded packs persist across normal application updates. Full removal of
application data during uninstall intentionally removes them too.

The NSIS template is pinned to Tauri CLI 2.9.6, commit
`f2e0405dc2d8bae949de6bb5e479bbf3cde401b6`. Its only change inserts the legacy
pack-preservation macro at the start of `PageLeaveReinstall`, before the old
uninstaller can remove bundled resources. The macro copies, rather than moves,
old `resources/voice` and `resources/speech` into staged application-data packs,
and does not overwrite an already preserved pack. Copy/publication failure
aborts before the previous installation is removed. This hook also runs from
the template's silent/passive reinstall path. Keep its ordering when upgrading
the pinned installer CLI/template. It does not add a migration hook to MSI.

The lean installer configuration excludes both heavy resource globs. Builder
preparation scripts can still create packs for development/inference tests;
their presence on the builder no longer adds them to the installer.

## Verification and remaining release checks

- `node scripts/test-release-offline.mjs`: source/UI/packaging contracts.
- `cargo test -p kelios --lib --offline`: local installer/download primitives.
- `scripts/test-offline-pack-migration.ps1`: compiles and runs a tiny silent
  NSIS fixture under a new workspace `target` directory. It checks nested-file
  preservation and no overwrite. It does not build/install the Kelios app.
- `postman simulation run postman/simulations/offline-download.sim.yaml
  --port 49120 --output ndjson`, then set `KELIOS_DOWNLOAD_TEST_BASE` to
  `http://127.0.0.1:49120/artifacts` and run the ignored
  `download_http_contract` Rust test. This executes the real reqwest client
  against range, ignored-range, corruption, size, server-error and slow cases.
  The mock was authored from HTTP semantics; no upstream-owner mock was
  available while the CLI was signed out. It is local, not deployed.
- Set `KELIOS_TEST_DOWNLOAD_PACK` to kokoro/captions/voxcpm2 and run the ignored
  `real_pack_download_install` test for live pinned upstream acceptance.
  VoxCPM2 can reuse `KELIOS_TEST_VOX_MODEL` via hard links for testing instead
  of downloading its already-present five-GB model again. Only the runtime
  needs a fresh network transfer in that test. Artifacts stay under `target`.

Full installed-application upgrade acceptance, visual desktop QA and MSI legacy
pack migration remain separate release checks. Do not treat a fixture or a
native check build as a rebuilt/released application installer.

### Recorded acceptance on 2026-10-20/21

- VoxCPM2: real public runtime download, reconstruction with the already
  downloaded pinned model (no repeat five-GB transfer), full integrity check
  and atomic installation: 105.56 seconds in the workspace acceptance test.
- Kokoro: runtime, model and all required source/notice downloads completed;
  an interrupted upstream source request recovered through bounded retry.
  Resumed acceptance finished in 80.75 seconds. The installed runtime then
  generated a non-silent speech WAV successfully (7.09 seconds).
- Captions: all pinned runtime/model/notices downloaded and the installed pack
  verified in 80.55 seconds. Its included public sample produced 23 timed words
  in the actual recognition smoke test (5.40 seconds).
- Local HTTP simulation: the real downloader passed resume, ignored Range,
  corrupt bytes, inconsistent Content-Range, oversized body, HTTP 404/503,
  bounded retries, cache reuse and prompt cancellation against a slow response.
- Real NSIS fixture: nested legacy copies preserved, originals retained, repeat
  migration did not overwrite installed packs. No Kelios app installer built.

These are measurements on the development machine, not promised installation
or generation times for other hardware/networks, nor desktop visual approval.
