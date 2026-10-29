# macOS qualification

Windows is the currently released platform. macOS source modules, signing and
notarization workflows exist; their presence does not establish an installed,
working release or Windows feature parity.

The last source audit was October 20, 2026 against `1cadb7f`. Its detailed
historical report is available in Git history. Findings below are areas to
recheck against the current source, not fresh claims that every old bug remains.
Application licensing has since been removed; obsolete licensing work is excluded.

Before advertising macOS support, qualify Apple Silicon and Intel builds for:

- Capture module visibility/imports and the shared microphone runtime interface.
- Packaged FFmpeg codecs, demuxers and filters used by actual import/export paths.
- Display/window/region capture, Retina/mixed-DPI coordinates, source loss,
  frame pacing and screen-recording permissions.
- Mouse/typing/caret metadata, zoom hotkeys and privacy-safe geometry fallback.
- Camera, audio mute/pause/sync, cleanup, microphone testing and annotations.
- Native speech/voice packs and secure AI/feedback credential storage.
- Overlay capture exclusion, Spaces/fullscreen, device switching and GPU loss.
- Editor source mapping, transitions, canvas, captions, persistence and recovery.
- Signed/notarized installed DMGs, dependency findings and corresponding sources.

Do not replace existing platform implementations or weaken Windows checks to
claim parity. Obtain real Mac build, permission, capture and decoded-export
evidence for the exact release candidate. See the
[release checklist](release-checklist.md),
[native previews](NATIVE_GPU_SOURCE_PREVIEWS.md) and
[AI privacy](AI_PRIVACY.md).
