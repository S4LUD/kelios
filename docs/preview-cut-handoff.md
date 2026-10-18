# Preview cut handoff

Incoming video slots are prepared up to 0.75 seconds before their timeline start.
This is a prefetch horizon, not added time or a playback/FPS limit. Slot assignment
explicitly positions the paused decoder even when adjacent clips share a file
URL and no new `loadedmetadata` event fires.

The handoff state machine uses one stable positioning request, then waits for a
decoded frame. A tiny detached canvas warms that frame without presenting future
footage through the outgoing clip's crop/opacity or advancing incoming source
time. A guarded animation-frame callback completes preparation. A ready slot is
promoted at its real boundary without another seek, outgoing freeze capture, or
mandatory extra boundary frame. Audio is never restarted by this visual handoff.
Video layers have no implicit CSS transitions for opacity, crop, or transform:
None remains an immediate hard cut even when adjacent clips use different visual
adjustments. Smart Zoom retains its own planned frame-by-frame animation, not a
second CSS interpolation. Removing an effect clears its compositor presentation
immediately upon the configuration update, without waiting for another RAF.

Late decoders cannot repeatedly chase an advancing boundary target. While normal
drift correction catches a late promoted decoder up, the RAF/audio transport
remains authoritative rather than rewinding to the incoming source start.
Drift correction never reissues a video seek while one is in flight. Explicit
seeks, replay, slot reassignment, and unmount invalidate pending preparation.

This fixes unintended preview cut/handoff delays. Schema 23 additionally replaces
new inserted holds with centered, duration-preserving effects: video keeps playing
while the effect runs within existing time. Older marked holds convert on decode;
see `inserted-transition-timing.md` for migration and preview/export guarantees.

Rust tests cover readiness phases, delayed decodes, gaps, rate conversion,
late entry, stale callbacks, and catch-up clock gating. Offline source guards
cover slot reuse, audio isolation, seek/replay cancellation and decoder seek
deduplication. Native/WASM checks do not establish actual WebView/GPU smoothness;
desktop cold/warm cuts and transition exits still need manual playback review.

Explicit seeks now mark the preview clock pending before touching decoders and
publish the new readout immediately. Stale/seeking clocks cannot reclaim transport
until they match the latest live position and clip range. A pending audio master
cannot be bypassed using video, even while paused or ended during its seek.
RAF continues from the new position while decoders catch up; no extra transition
timer, hold, or duration is added. Decoder clock adoption is forward-only between
explicit seeks, and video timeupdate/play/pause/ended events cannot overwrite an
outstanding seek. Regression tests cover repeated backward seeks across the same
effect, superseded seek completions, wrong slots, and backwards decoder samples.

Clock adoption also retains a real-frame-time floor: clamping a lagging sample
only to the previous position would freeze transport until the decoder caught up.
Late/repeated samples now advance with RAF instead of creating that plateau.
Natural slot promotions do not invoke the reactive seek path, even when their
mapping changes; prepared frames are kept intact and ordinary playback drift is
handled by `video_sync`. Paused edits and explicit seeks retain decoder seeking.
Tests exercise a continuously lagging handoff, repeated decoder samples, and
natural versus explicit source changes.
