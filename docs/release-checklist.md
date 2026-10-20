# Release acceptance checklist

This retains the outstanding release gates from the archived implementation
plan, without its historical progress logs. It is not release certification.
Record fresh evidence against the exact release candidate; old test counts are
not proof that a current build has passed.

- [ ] Qualify advertised editor features on real Windows preview and decoded
  export: source mapping, transitions, speed, camera shapes, drawings, captions,
  canvas layouts, visual effects, long recordings and sample-accurate audio.
- [ ] Verify packaged native GPU/camera presentation, source/device loss,
  fullscreen, DPI changes, restored/maximized windows and keyboard/accessibility
  behavior. Do not substitute mocked GPU results or developer visibility overrides.
- [ ] Exercise cancellation, late responses, stale project revisions, atomic
  edits, Undo/Redo, durable receipts, crash recovery and source preservation.
- [ ] Exercise existing-profile migration, denied secure storage, offline/error
  recovery, restarts and representative large compressed-media fixtures.
- [ ] Qualify named OpenAI-format and Claude-format model routes and supported
  tools with authorized live-provider tests. Those tests were declined; do not
  send paid requests without new authorization or claim a qualified model.
- [ ] Verify provider failures, malformed/oversized responses, unsupported
  modalities and accurate limitations without disturbing unrelated editor state.
- [ ] Verify consent-limited outgoing context, prompt-injection resistance,
  path/URL/redirect restrictions, auxiliary-window isolation and canary privacy.
  Credentials must stay in secure storage; removing AI access must not disable
  manual recording/editing/export. See [privacy](AI_PRIVACY.md).
- [ ] Review current dependency/security findings and binary maintenance risk.
  Resolve Windows FFmpeg corresponding-source closure before public distribution;
  see the [distribution review](FFMPEG_DISTRIBUTION_REVIEW.md).
- [ ] Retain fresh automated, resource, installed-app and platform QA evidence
  with artifact hashes. Obtain release-owner acceptance with no unresolved
  release-blocking issues; compilation alone does not establish production readiness.

Current supported/blocked tools are generated from the executable registry in
[AI_TOOL_CAPABILITIES.md](AI_TOOL_CAPABILITIES.md). Native presentation boundaries
are documented in [NATIVE_GPU_SOURCE_PREVIEWS.md](NATIVE_GPU_SOURCE_PREVIEWS.md).
