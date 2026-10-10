# Local preparation and chat retry contract

- Canonicalize the project location before computing the generated-assets namespace relative to the transaction store's canonical asset root. Use one helper for planning and proposal preparation, including Windows extended-length paths.
- Preserve source hashing, leases, revision checks and explicit Apply. Do not bypass preparation or weaken transaction validation to make inference work.
- Distinguish local store, source verification, namespace, worker and timeout failures with safe messages, without leaking paths or keys.
- The current user turn is provisional while generating. Commit the user/assistant pair to chat history only when the native result succeeds for the current request/revision. Failure or cancellation removes the provisional bubble, keeps the composer text and cannot add failed turns to future model context.
- Remove legacy trailing unanswered user turns when sending again. Never deduplicate successful conversations by text: repeating the same message after success is valid.

Source parsing (native Rust 2021, UI Rust 2024) and whitespace checks passed. Added regression coverage for ordinary/canonical project roots, directory/file namespaces, out-of-root rejection, failed retry cleanup and preservation of successful repeated messages.

Builds, regression execution and live-provider acceptance pending; no build or paid inference request run for this change. The Windows path mismatch is a concrete code defect; the screenshot's generic error alone cannot exclude other local media/access/timeout failures, which now report distinct safe messages.
