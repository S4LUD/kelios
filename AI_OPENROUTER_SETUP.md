# OpenRouter setup and resource contract

Phase 0 specification — October 8, 2026. Updated October 9: Phase 3 now
implements local Windows secure storage, Assistant-panel setup and a bounded
synthetic connection probe. The user subsequently confirmed live connection/UI
testing and requested Phase 3 closure. No exact model/route was recorded, so
this is user acceptance, not a named-model certification. See
`AI_PHASE_3_PROGRESS.md` for exact implemented scope, limits and pending gates.

## User setup

Superseded setup, October 9: the current setup is provider-neutral and supports
multiple model profiles, full inference endpoint URLs, and per-profile keys.
The routing dropdown is removed. Standard provider/account policies apply;
existing legacy settings migrate after Save. See `AI_MODEL_PROFILES.md` for
the current implementation and required verification. The remainder of this
document records the earlier OpenRouter-only phase specification, not current
setup requirements or current privacy guarantees.

The assistant's setup view must contain:

- Provider: OpenRouter (fixed for the first release).
- API key: masked entry, stored by Rust in Windows Credential Manager; Replace and Remove actions. Never reveal an existing stored key.
- Model ID: editable text field, optionally backed by model discovery; no hardcoded model or silent fallback.
- Test connection / capability probe; sends no project context. Explain any billable inference probe before running it.
- Status: Not configured, Verifying, Ready, Invalid key, Unsupported model/capability, Privacy-compatible route unavailable, or Connection failed.
- Privacy summary, request ceilings, and routing-policy explanation.

Save non-secret model/provider preferences separately from credentials. Clearing/replacing either configuration invalidates owned requests/proposals. No Supabase setup is needed.

## Adapter requirements verified against current official documentation

OpenRouter exposes model metadata, including supported parameters. Use discovery as an initial filter, not proof of working tool calls; then run a bounded live probe for the entered model. Keep the complete assistant tool-call message and matching tool result IDs in subsequent requests, and include the tool definitions again. Kelios, not the provider, validates/dispatches client tools. [Model discovery](https://openrouter.ai/docs/api/api-reference/models/list-all-models-and-their-properties), [client tools](https://openrouter.ai/docs/guides/features/tool-calling)

Use `provider.require_parameters: true` to avoid routes that ignore required features. Set `provider.data_collection: "deny"` and `provider.zdr: true` as the initial privacy policy; no compatible route means refusal, not relaxed privacy. Inference backend fallback within the same selected model is permitted only among compatible routes; model fallback is disabled. Record the actual route used. Route pinning, if offered, must distinguish backend fallback from model changes. These policies cannot guarantee all third-party behavior. [Provider routing](https://openrouter.ai/docs/guides/routing/provider-selection)

Do not enable OpenRouter server tools, remote plugins, web search, or file/container services. Native editor tools are sufficient. ZDR routing concerns inference endpoints, not all third-party tool services. [ZDR scope](https://openrouter.ai/docs/guides/features/zdr)

Key validation may use the authenticated current-key endpoint; do not send its raw response or credential metadata to the model/UI logs. Key validity alone does not prove inference credits, model access, or tool support. [Current key API](https://openrouter.ai/docs/api/api-reference/api-keys/get-current-api-key)

## Model qualification

There are **no recorded qualified model IDs yet**. User-confirmed connection
acceptance closes Phase 3 but does not bypass the following runtime checks.
User-selected IDs must pass:

1. Non-empty/length-bounded model ID, current model access/discovery check.
2. Tool-call parameter compatibility and one bounded deterministic read-tool round trip.
3. Malformed/refused/partial response handling through the native validator.
4. Text-only explicit-edit evaluations before enabling editing requests.
5. Separate image/audio capabilities before enabling those context types.
6. Recorded model/route/build/date and results in `AI_ACCEPTANCE_RESULTS.md`.

If a model changes, rerun the probe; qualification is not inherited from another model name. Reasoning response metadata, if required for tool continuity, must be handled as opaque bounded provider state, not privileged instructions. Do not log or fabricate hidden reasoning.

## Fixed network surface

Native HTTP uses the OpenRouter HTTPS origin and known API paths for models, key verification, and chat requests. No user/model-provided arbitrary endpoint, redirect, URL attachment, header, certificate bypass, or embedded WebView HTTP credential handling. Keys never reach model prompts. Selected frames/audio are prepared locally and sent only through approved modality paths.

## Initial native-enforced ceilings

These are product engineering limits to implement/test, not current runtime protection or provider guarantees. The smaller of these limits and verified provider limits always applies.

| Resource | Initial value |
|---|---|
| Concurrent planning | One request per editor session |
| User instruction | 8 KiB UTF-8 |
| Model ID | 256 bytes, no URL/newline/control characters |
| Tool rounds / total calls | 8 / 32 |
| Operations / proposal | 100 |
| Tool argument body | 64 KiB per call; 512 KiB aggregate |
| JSON nesting | 16 levels |
| Prompt context | 50% of verified model context, also capped at 32,000 tokens |
| Completion | At most 4,096 tokens, reduced to provider/model room |
| Provider response | 8 MiB aggregate stream/body; reject incomplete/truncated arguments |
| Context preparation | 30-second soft deadline, cancellable |
| Connect / text planning | 10 seconds / 120 seconds total request deadline |
| Transient retries | At most 2 within total deadline; respect Retry-After; no auth/schema retry |
| Frame sampling | Up to 8 frames; 1280px longest side; 512 KiB/frame and 4 MiB total |
| Cloud audio selection | At most 120 seconds and 16 MiB per approved analysis request |
| Analysis deadline | 300 seconds, cancellable, separately consented |
| Local analysis cache | 256 MiB, least-recently-used eviction; exclude originals/history assets |
| Local redacted diagnostics | 2 MiB file limit; 3 files total; no prompt/response/key/path content |
| Candidate source/canvas | No silent downscale; preflight software/codec/memory limits and display predicted dimensions |

Initial Canvas AI-Apply resource policy: reject if generated canvas exceeds 8192px on either side or 33,554,432 pixels; show why and leave the project untouched. This is an AI-operation guard, not a claim that every accepted encoder/device configuration works. Keep manual editor support unchanged; resource/encoder tests may require stricter limits.

Unknown tokenization/context/pricing must not be treated as zero. Until a safe context bound is known, disable requests for that model. Cost estimates include all tool rounds and analysis requests; provider-side cancellation cannot promise zero billing.

## Required tests

- Tool definitions and tool results remain valid across multiple rounds and parallel tool-call responses; edit intentions still enter one reviewed ordered proposal.
- A route cannot ignore tool/structured parameters, bypass privacy filters, change the selected model, or enable provider server tools.
- Unsupported modality, stale metadata, no credits, inaccessible model, invalid key, outage, timeout, and oversized streams fail clearly.
- No fallback exposes extra context or forwards credentials to another origin.
- Windows secure-store failures have no plaintext fallback.
- Phase 3 live connectivity was user-confirmed. Exact model IDs/routes were not supplied; source/docs review and this confirmation do not establish a named-model editing qualification.
