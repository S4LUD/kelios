# Provider-neutral model profiles and conversational editor chat

Source changes: October 9, 2026. Not a release certification. No builds, tests,
installer generation, or billable inference calls were run for these changes,
as requested by the user. Rust formatting/source inspection are not substitutes
for the acceptance checks below. This does not close Phase 5 or its gates.

## Connection settings

The settings view is now a model list with edit/delete icons. Add/edit opens a
centered native HTML dialog inside the existing application WebView—not another
Tauri window. Deleting uses a separate confirmation dialog. The form has only
connection fields, optional collapsed request limits, one brief policy/charge
notice, and Cancel / Save & test. Diagnostic controls, probe checkboxes and long
qualification descriptions are removed. Save & test explicitly selects the
saved profile and runs the existing synthetic qualification when needed;
cosmetic edits to an already-qualified active profile skip another paid probe.
Closing a pending test completes cancellation even if its begin ID arrives late.
Modal focus trapping and Escape/backdrop cancellation use the browser dialog
layer. Cancel has an explicit enabled-only hover state.

- Add up to 32 saved model profiles with a name, exact model ID, full HTTPS
  inference endpoint, API format, and secure API key.
- Supported formats: OpenRouter, direct OpenAI Chat Completions, direct Anthropic
  Messages, and OpenAI-compatible Chat Completions (including MiMo).
- Model IDs are user-entered, not a guessed list or automatic provider fallback.
- New installations do not preselect OpenRouter or supply a key/endpoint.
- Existing OpenRouter model/key migrates as the `legacy` profile. Saving once
  converts it to the disclosed standard account/provider routing policies.
- The existing shared picker is used for profile and format selection; no native
  browser select menu or separate routing selector.
- OpenRouter capability metadata is used only by its own adapter. Other APIs use
  explicit user-configured context/output ceilings, not invented pricing or
  verified model specifications. Unknown cost is displayed as unknown.
- Test still verifies a real two-round synthetic function-call exchange, not
  just whether a basic text query succeeds. Text-only models cannot edit safely.
- Chat Send requires a saved active model/key and a non-empty message, not a
  recent synthetic-test result. Startup/model switches no longer lock Send.
  Actual requests still enforce native model/request budgets, authenticated
  response validation, typed tools, revision guards and explicit user Apply.

## Adapter boundaries

OpenRouter compatibility correction: standard requests now omit the `provider`
override entirely rather than requiring all optional parameters to be supported.
The synthetic first round uses `tool_choice: auto`, matching the editing loop,
instead of forcing a named-function selection. Optional reasoning is not forced
off during probing, and probes use the configured bounded output ceiling rather
than 512 tokens. Complete tool-call/marker/continuity validation remains required.
Public metadata confirmed the reported Poolside free model exists and advertises
tools/tool_choice; no authenticated or billable inference was performed to
certify that these source changes resolve the user's live route failure.
Reference: [OpenRouter routing parameter requirements](https://openrouter.ai/docs/guides/routing/provider-selection#requiring-providers-to-support-all-parameters).

The native planner continues to operate on the existing validated tool contract.
Only transport request/response formats change:

| Format | Auth | Request/continuity |
| --- | --- | --- |
| OpenRouter | Bearer | Chat Completions; standard routing, no ZDR/no-collection filter |
| OpenAI | Bearer | Chat Completions; `max_completion_tokens`, no router-only fields |
| Anthropic | x-api-key + anthropic-version | Messages system blocks, tool_use/tool_result blocks, preserved opaque thinking blocks within one request |
| Compatible / MiMo | Bearer | Chat Completions; no router-specific provider/reasoning options; full assistant continuity |

Official protocol references: [OpenAI Chat Completions](https://developers.openai.com/api/reference/resources/chat/subresources/completions/methods/create),
[Anthropic Messages](https://platform.claude.com/docs/en/api/messages/create),
[MiMo chat API](https://mimo.mi.com/docs/en-US/api/chat).

Responses must still satisfy tool names/schemas, matching call IDs, bounded
response sizes, request ceilings, and native permissions. Arbitrary server tools,
Apply/export calls, private notes, media upload, and model-selected URLs remain
unavailable. Streaming is not implemented; a pending status is shown until a
bounded response arrives. This is not a universal adapter for every vendor API.

## Local persistence and security

- `ai-profiles.json` in application config stores only active profile ID and
  non-secret profile metadata. Writes use the existing atomic writer.
- One key per profile in Windows Credential Manager. Legacy key target is kept
  for migration; new targets are `Kelios/AI/Profile/<UUID>/APIKey/v1`.
- Changing an endpoint or format requires a new key and creates another profile,
  preserving the old endpoint/key binding even if a metadata write fails.
- Endpoints require HTTPS and prohibit URL credentials, query secrets, and
  fragments. Redirects, billable automatic retries and proxy forwarding remain off.
- Switching, changing request settings, deleting or replacing keys invalidates owned requests,
  qualifications, structural grants and pending proposals. Switching to a
  different profile does not require another synthetic test to send a message;
  selecting the active profile does not discard a successful verification.
- Cosmetic profile renames preserve qualification and request ownership. Profile
  deletion has a separate confirmation before its secure key is removed.
- A failed metadata write can leave a newly created orphan secure credential;
  no secret is written to JSON and no failed write authorizes inference.

## Chat and disclosure

- User and assistant turns appear as a thread above the message composer.
- Clicking Send or pressing Enter initiates that request; Shift+Enter adds a newline. IME composition is not
  submitted by Enter. Thread scroll follows new messages, not unrelated clicks.
- Compact composer: auto-growing one-to-four-line input, selected model and
  chevron-up Send icon aligned in one row. Additional lines scroll inside the
  input. Send becomes a Stop icon during a request. Provider-neutral setup stays
  behind the settings gear; Enter hints, context controls, consent checkboxes,
  and the New chat button are removed from the composer.
- The composer is a separate flex footer, not part of the scrollable thread.
  Its plain-text model dropdown opens upward within the composer bounds and
  stays borderless across themes. No idle Ready label is shown.
- Send enters the running state synchronously and becomes Stop immediately.
  Cancel during preparation is checked after each await; stale progress/replies
  cannot revive a stopped request. Native cancellation remains cooperative;
  a provider may still charge for a request already accepted remotely.
- Visible history bounded to 128 turns; request history at most eight recent
  turns and 16 KiB. Native validation independently restricts roles to user/
  assistant, limits history to 16 turns/32 KiB, and applies the prompt ceiling.
- No system messages, reasoning blobs, raw tool results or keys enter history.
- Current project metadata is collected again on each approved request. Old
  assistant claims do not authorize edits or replace native review.
- The simplified composer grants structural metadata only, not transcript text
  or media sampling. Transcript-reading/removal tools remain unavailable without
  a native transcript grant. Project changes clear conversation and invalidate
  the active request. No content permission is silently expanded by hiding UI.
- Apply remains explicit, revision-scoped and grouped for Undo. Old messages have
  no independent Apply buttons. Native Apply/Undo events are recorded in chat.

## Acceptance required before release

- [ ] User builds/checks frontend and native targets; run adapter/profile/planner
      tests, including isolated credentials and malformed-response fixtures.
- [ ] Legacy migration preserves its saved key; Save removes old strict filters.
- [ ] Add two models on one provider and another provider; verify model selection,
      reload/restart, editing a profile, removal, and no cross-provider auth reuse.
- [ ] OpenRouter free model: synthetic continuity, follow-up chat, reviewed edit,
      Apply and Undo. Account policies/model availability can still reject requests.
- [ ] OpenAI tool-capable model: auth, dated snapshot normalization, output budget,
      tools, completion response, cancel, invalid key, exhausted budget.
- [ ] Anthropic tool-capable model: auth/version header, parallel results, complete
      assistant blocks, refused/truncated/malformed results, Apply and Undo.
- [ ] MiMo tool-capable model: Bearer auth and assistant/reasoning continuity.
- [ ] HTTPS validation, redirect refusal, inaccessible endpoint, over-large data,
      credential-store failure and atomic metadata-write failure.
- [ ] Rapid profile switches/setup navigation, active request cancellation,
      stale revisions, transcript grant changes, project changes and thread reset.
- [ ] Chat UI in restored/maximized windows and light/dark themes; long messages,
      scrolling, sticky composer, keyboard interaction and screen-reader labels.
