# Phase 3 — Secure OpenRouter connection

Date: October 9, 2026. Status: **CLOSED — automated checks plus user-confirmed provider/UI acceptance.**

## Implemented

- Connection setup is in the existing editor Assistant panel. It has an exact
  model-ID field, masked key entry, Save/Replace, Remove, explicit billable-probe
  approval, Test connection, Cancel, and Clear connection diagnostics. Status is
  local to this panel; unrelated recorder/editor buttons do not share its busy
  state. Closing the panel clears typed secrets/approval and cancels its probe.
- Windows Credential Manager holds the API key under a fixed Kelios target.
  Other platforms are refused. No plaintext/session fallback is implemented.
  Saved keys are never returned to the WebView. Native secret strings and the
  retrieved OS buffer receive best-effort zeroization. HTTP authentication
  headers inevitably involve memory copies; protection against a compromised
  process/OS is not claimed.
- Only the non-secret model ID is saved in `ai-connection.json`, separate from
  recording preferences and projects. Save/remove cancel owned tests, invalidate
  proposals and discard transcript grants. A preference-write failure is
  reported explicitly: a separately saved credential may remain in the vault,
  but the connection is not qualified and the model must be saved/tested again.
- Credential/config/probe commands require the trusted Windows main-window
  origin. Credential/filesystem work runs on background workers. The probe
  never accesses project/media/notes/teleprompter/clipboard context.
- Native HTTPS uses reqwest 0.13.5/Rustls and fixed OpenRouter paths: key, models,
  chat completions. Certificate verification is enabled; redirects, automatic
  protocol retries, system proxies and TLS key logging are disabled. No custom
  endpoint/header, remote asset, server tool, plugin or model-fallback input
  exists. Auto/free routers, presets and online/tool-enabled model suffixes are
  refused. Known free/nitro endpoint-selection suffixes may normalize only to
  the same selected base model, never a different model.
- Model discovery checks exact ID, text input/output, required tools/tool-choice/
  max-token parameters, tokenizer metadata, known context/output limits and
  finite nonnegative prompt/completion pricing. Missing metadata fails closed.
  This fixed synthetic probe uses a conservative byte/envelope context bound,
  not a claim of precise production conversation tokenization.
- Explicit Test verifies the key, fetches metadata and performs a two-round
  synthetic tool/result exchange. Definitions and the complete bounded assistant
  tool-call message (including opaque reasoning continuity fields) are carried
  into round two with matching call IDs. Unknown functions, extra/partial tool
  arguments, refusals/truncation, incomplete/malformed responses, unexpected
  modalities and model substitution are rejected.
- Every inference request enforces `require_parameters=true`,
  `data_collection=deny`, `zdr=true`. Same-model backend fallback may select
  compatible inference providers; actual route names from both rounds are
  reported. Privacy constraints are never relaxed. These parameters and the
  probe do not certify third-party retention behavior.
- One native-owned test slot, one-use start, cancellation, configuration
  generation checks, reservation expiry, 10-second connect, 30-second read and
  120-second overall inference-test deadline. Each of two generations is capped
  at 512 completion tokens; provider responses share an 8 MiB cumulative body
  limit, enforced for declared and chunked bodies.
- Only idempotent auth/discovery GETs retry transient status errors, at most
  twice. Retry-After integer seconds are respected; excessive/unsupported waits
  are refused. Inference POSTs never automatically retry ambiguous failures,
  avoiding accidental duplicate generations/billing. Cancellation cannot recall
  requests already accepted by a provider or guarantee zero charges.
- No raw provider/error bodies are surfaced or logged. Diagnostics accept only
  fixed outcome categories plus time/event metadata, at most three 2 MiB files.
  Writes/rotation/clear are serialized; reparse/symlink targets are rejected.
  Clear deletes only the three known owned files, not recordings/assets or a
  recursive directory. Diagnostic I/O failure does not trigger inference retry.
- A successful result says **Connection probe passed**, not “editing ready”.
  Qualification is memory-only, expires after one hour and does not survive
  config changes/restart. Actual instruction editing remains Phase 4; image,
  audio and transcription analysis remain disabled.

## Verification

- `cargo test --workspace --quiet`: **303 passed**, 2 ignored entries. The crash
  helper is exercised by its parent; large export resource test was not rerun.
- Fifteen Phase 3 tests: key input limits; actual Windows vault write/read/delete
  with a unique synthetic test target; fixed endpoint/model/privacy constraints;
  missing metadata/pricing/context; response validation and reasoning continuity;
  retry categories; cancellation before/during network work; local native HTTP
  two-round probe; redirects; declared/chunked oversized bodies; invalidation/
  expiry; preference secret-field rejection; bounded/clear-only diagnostics.
- `cargo check -p kelios --release`: passed.
- `cargo check -p kelios-ui --target wasm32-unknown-unknown`: passed.
- `cargo clippy -p kelios --lib --no-deps`: passed with seven pre-existing
  transaction/mutation style/API warnings; not a warning-free lint result.
  An initial concurrent run hit Windows sidecar-file access denial while export
  tests were active; sequential rerun completed.
- Browser skill setup/recovery returned no connected browser (`[]`). No live
  UI/screenshot acceptance is claimed. No new packaged installer was built.
- No actual OpenRouter key/model/route was used by the agent. HTTP tests used localhost and
  synthetic data; OS secure-store tests did not read/write the production key.

## Phase 3 completion

- [x] Native secure storage, HTTPS and trusted-window-only commands.
- [x] Model discovery/probe, setup UI and privacy/cost disclosure.
- [x] Cancellation, response limits, bounded retries/deadlines and safe diagnostics.
- [x] Real-provider connection test — user-confirmed October 9, 2026.
- [x] User acceptance of the Phase 3 UI/release gate — user confirmed the
  connection and save/replace/remove/cancel checks and requested closure.

Acceptance update: after being asked whether the OpenRouter connection and
save/replace/remove/cancel controls had been tested, the user answered “yes
close it.” The remaining Phase 3 gates are accepted as **user-verified**, not
waived and not independently agent-tested. Exact model ID, actual route,
build mode/identifier and detailed restart/negative-scenario evidence were not
provided. This closes the user's Phase 3 gate; it does not create a named-model
certification or imply that every unreported scenario was independently run.
Later editing/analysis/release gates and runtime capability probes remain intact.

In the app: open the right Assistant panel, enter your model ID/key and save.
Approve the disclosed potentially billable synthetic test, then Test connection.
Report the model ID, displayed route/result and build mode—**never send the key
in chat**. Replacing/removing the key must leave manual editing/export usable.
Restart must remember the model/key-presence but require another test, without
revealing a saved secret. A probe pass does not replace later editing-quality,
request-context permission, rendered-output and installed-release evaluations.

## Sources checked for this adapter

- [OpenRouter model metadata](https://openrouter.ai/docs/api/api-reference/models/list-all-models-and-their-properties)
- [Tool-call continuity](https://openrouter.ai/docs/guides/features/tool-calling)
- [Routing/privacy parameters](https://openrouter.ai/docs/guides/routing/provider-selection)
- [Current-key endpoint](https://openrouter.ai/docs/api/api-reference/api-keys/get-current-key)
- [Reqwest client controls](https://docs.rs/reqwest/0.13.5/reqwest/struct.ClientBuilder.html)
- [Windows credential writes](https://learn.microsoft.com/en-us/windows/win32/api/wincred/nf-wincred-credwritew)

Documentation review is not live-provider qualification.
