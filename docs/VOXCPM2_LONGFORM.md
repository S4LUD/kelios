# VoxCPM2 long-script generation

Kelios's existing 4,000-character script input remains unchanged. This change
does not claim unlimited text or output duration. Existing audio validation
still accepts at most 600 seconds per final generated clip.

## Native worker contract

The pinned OpenBMB source revision is recorded in `scripts/voxcpm-model.lock.json`.
Its high-level `VoxCPM.generate` accepts a single utterance; it also exposes
streaming and lower-level prompt-cache APIs. Streaming audio chunks are not the
same thing as automatic paragraph splitting. Kelios implements section planning
in the native application, using the existing protocol-v1 batch worker, which
loads the model once for all pending utterances. No replacement pack or model
download is required for this fix.

Sections contain at most 300 Unicode characters. Prefer sentence/paragraph
boundaries, then whitespace, then a Unicode-safe boundary for uninterrupted
text. Punctuation and non-whitespace text are retained. Each section retains the
request's mode, description, reference audio, exact reference transcript, and
consent settings. This does not guarantee identical prosody across boundaries;
independent narration/design utterances can vary in timbre. Human listening
review of long-form continuity remains required. No claims of seamless
cross-section voice identity should be made from file-integrity tests alone.

Only completed mono PCM16, 48kHz WAV sections are accepted. Assembly writes a new
WAV header and copies sample data in order, without resampling, time stretching,
or dropping speech. Existing model-generated pauses are retained; no fixed
silence or synthetic crossfades are inserted. Temporary output is atomically
published only after all sections pass validation. The existing revision-checked
editor transaction still controls timeline publication.

## Timeout and cancellation

Caption recognition and Kokoro retain their previous 600-second deadline.
VoxCPM2 has no fixed whole-job duration cutoff. Every second, its Windows worker
is checked for increasing kernel/user CPU time or an updated completed-section
counter. Thirty minutes without either signal terminates the worker and reports
an unresponsive job. CPU work is an activity heuristic, not proof that the model
is advancing: a busy-looping model still requires explicit user cancellation.
Non-Windows fallback observes section completion only; no macOS runtime parity
qualification is implied. Cancellation is still checked at the existing 20ms
process-poll interval and during assembly; no partial audio reaches the timeline.

## Progress IPC

`get_editor_narration_status` retains `state`, `completed`, `total`, and `error`.
The original counters continue to describe final voice clips, not text sections.
New additive fields are `section_completed`, `section_total`, and `phase`.
Phases are `verifying`, `generating`, `assembling`, and `complete`; generating
includes model loading until the existing worker reports completed sections.
The UI defaults absent fields for backward compatibility and never estimates a
token-level percentage. File progress is capped at the planned section count.

## Retrying

Only the last failed, uncanceled job can retain section files for an exact retry
in the same application session. Its key hashes text, timing, voice options,
reference ID/transcript/consent, project path, revision and preview mode.
Changing any of these starts a fresh temporary job. Validated sections are
reused; missing or incomplete sections alone are submitted to the worker.
Already-completed final audio is reassembled from sections without synthesis.
Starting another request, closing the application, or canceling abandons this
retry opportunity. This is not persistent, cross-restart checkpointing.

## Verification scope

Native tests cover multilingual splitting, exact non-whitespace text retention,
PCM sample order, malformed/truncated input, atomic assembly/cancel behavior,
progress counters, retry eligibility and timeout policy. An explicit ignored
test `real_longform_and_cached_retry` uses the installed frozen CPU worker and a
synthetic English story, then checks a byte-identical cached retry without
modifying user projects or voices. This test does not certify speech accuracy,
voice continuity, subjective seam quality, or desktop rendering.

Real Windows CPU acceptance on 2026-10-21 passed with the existing frozen pack:
two sections, 26.4 seconds of assembled native-rate audio, approximately 530
seconds for initial synthesis and 14.17 seconds for the cached retry. The
retry's output was byte-identical and section modification times were unchanged.
Artifacts remain under `target/longform-acceptance-VroBeo`; no user recording
was used. Timeout behavior beyond ten minutes is covered by the policy test,
not by claiming this shorter real run crossed that boundary.

Upstream implementation: https://github.com/OpenBMB/VoxCPM/blob/cce58a5b59303c9bd63d12f23afe6a49a4a80c59/src/voxcpm/core.py
