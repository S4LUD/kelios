# Chat streaming contract

- Editor inference requests use SSE (`stream: true`); connection probes remain unchanged.
- OpenAI, OpenRouter and compatible Chat Completions streams aggregate content and indexed function arguments. Anthropic Messages streams aggregate indexed text, tool input and opaque thinking/signature blocks.
- UI delivery uses targeted `kelios-ai-stream` events to the trusted main WebView. The listener is attached before inference starts; request/revision/sequence guards reject stale updates. No 80ms request-status polling remains.
- Answer text and user-requested readable provider thinking are capped at 16 KiB each. Keys, tool arguments, encrypted/redacted reasoning and signatures never enter events. No reasoning-generation setting is changed.
- The bridge coalesces received snapshots on `requestAnimationFrame`, without a typing timer. Text uses the existing sanitized Markdown renderer. Tool rounds replace provisional answer text, while readable thinking accumulates across rounds. Only validated final messages enter chat history; thinking is displayed separately and excluded from subsequent chat context.
- Thinking is collapsed by default; clicking its summary toggles visibility. The choice persists across updates/completion within the mounted chat. No thinking section is shown when the provider supplies none. OpenAI hidden reasoning is not exposed; reasoning summaries require compatible provider support, as described in the [official reasoning documentation](https://developers.openai.com/api/docs/guides/reasoning).
- A complete terminal stream and the existing model, finish-reason, tool, budget and revision validation are required before a reply/proposal completes. Partial functions are never dispatched. Stop/project/model changes invalidate provisional output and drop the network request; no automatic inference retry.
- If an endpoint ignores streaming and responds with JSON, consume that same response once. Never make a second billable request for a streaming fallback.

Protocol references: [OpenAI](https://developers.openai.com/api/reference/resources/chat/subresources/completions/streaming-events), [OpenRouter](https://openrouter.ai/docs/api_reference/streaming), [Anthropic](https://platform.claude.com/docs/en/build-with-claude/streaming).

Source parsing and whitespace checks passed. Added five parser regression tests and a native HTTP test covering SSE and single-response JSON fallback; these tests have not been run.

On explicit request, `cargo tauri dev` verified the frontend and native builds and launched the app. Fixed two Rust 2021 let-chain incompatibilities and Dioxus's static-key rejection found by that run. Stopped the dev session and confirmed its app/server processes exited.

Acceptance pending: regression execution, live streaming for each configured protocol, Stop during text/tool input, stale response rejection, Markdown while incomplete and after completion. No paid requests run for this change.

Pushed-UI/thinking update: source parsing, JavaScript syntax and whitespace verification passed. Offline `node scripts/test-editor-ai-stream.mjs` checks passed for batching, ordering and teardown (including teardown before listener registration completes). Added unrun Rust coverage for stale request/sequence rejection and exclusion of encrypted reasoning/signatures. No model checks, builds or inference calls run for this update. Native/UI compile and interactive toggle acceptance remain pending.
