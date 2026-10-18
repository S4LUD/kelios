// Source wiring complements the executable Rust handoff state-machine tests.
// No app launch, devices, real media, or browser automation.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {readEditorCssSources} from './read-editor-css-sources.mjs';
const read=path=>readFileSync(new URL('../'+path,import.meta.url),'utf8');
const handoff=read('src/app/features/editor/playback/handoff.rs');
const promotionStart=handoff.indexOf('Action::Promote =>');
assert(promotionStart>=0,'The production promotion branch must be inspected');
const promote=handoff.slice(promotionStart,handoff.indexOf('#[cfg(test)]'));
assert(!promote.includes('freeze_editor_preview_frame()'),'Ready handoffs must not freeze the outgoing frame again');
assert(!promote.includes('set_current_time('),'Promotion must not seek toward a continually advancing target');
assert(!promote.includes('sync_editor_preview_audio'),'Visual handoffs must not restart or seek audio');
assert(handoff.includes('prime_decoded_frame(&next)'),'Validate/warm the paused decoded frame before the cut');
assert(handoff.includes('next_animation_frame().await'),'Prime asynchronously before promoting');
assert(handoff.includes('preparation_current('),'Ignore preparation after seek, reassignment, replay or unmount');
const slots=read('src/app/features/editor/editor_video_slot.rs');
assert(slots.includes('use_reactive!(|(mapping,preparation_slot)|'),'Same-src slot reuse must explicitly prepare the changed clip mapping');
assert(slots.includes('media.set_current_time(source_start)'));
assert(slots.includes('!media.has_attribute("data-handoff-catching-up")'),'Legacy media events must not rewind catch-up playback');
for(const event of ['onplay:','onpause:']) {
  const handler=slots.slice(slots.indexOf(event),slots.indexOf('},',slots.indexOf(event)));
  assert(handler.includes('editor_playback_timeline_seconds().or_else(editor_preview_live_timeline)'),
    'Video play/pause events must follow the authoritative clock, not seek imported audio backward during handoff');
}
const sync=read('src/app/features/editor/playback/video_sync.rs');
assert(sync.includes('begin_editor_seek(timeline_seconds)'), 'Every explicit seek must invalidate stale clock ownership');
const seekGuard=read('src/app/features/editor/playback/seek_guard.rs');
assert(seekGuard.includes('media.seeking() || media.ready_state() < 2'), 'Pending decoders cannot own transport');
assert(seekGuard.includes('editor_preview_live_timeline()'), 'Readiness follows the latest live seek, not a captured old target');
const clock=read('src/app/features/editor/preview/playback_clock.rs');
assert(clock.includes('advance_playback_clock(media_timeline, clock_timeline, elapsed)'),
  'Settling media clocks must neither rewind nor freeze a transition');
const seekSync=read('src/app/features/editor/preview/seek_sync.rs');
assert(seekSync.includes('requested && !seeking && (!playing || pending)'),
  'Natural handoffs must not seek; explicit requests must not restart an in-flight seek');
for(const event of ['onplay:', 'onpause:', 'onended:']) {
  const handler=slots.slice(slots.indexOf(event),slots.indexOf('},',slots.indexOf(event)));
  assert(handler.includes('if editor_seek_pending() { return; }'), 'Old media events must not override the latest seek');
}
assert(slots.includes('&& !editor_seek_pending()'), 'Timeupdate cannot write a stale seek position');
const playback=read('src/app/features/editor/editor_playback.rs');
assert(playback.includes('editor_seek_pending() || (!audio.ended() && !audio.paused()'),
  'A seeking/paused audio master must not be replaced by a stale video clock');
assert(sync.includes('drift.abs() > 0.25 && !media.seeking()'),'Do not repeatedly seek a decoder that is still seeking');
assert(sync.includes('remove_attribute("data-handoff-catching-up")'),'Explicit seek must reset catch-up state');
const replay=read('src/app/features/editor/playback/replay.rs');
assert(replay.includes('remove_attribute("data-handoff-catching-up")'),'Replay must reset catch-up state');
const mediaRule=readEditorCssSources().match(/(?:^|\n)\.editor-preview-media\s*\{([^}]+)\}/)?.[1];
assert(mediaRule && /transition:\s*none\s*;/.test(mediaRule),'None must be a hard cut: no implicit CSS blend/zoom/crop animation');
assert(!read('src/app/features/editor/preview/video_presentation.rs').includes('120ms ease'),
  'Inline presentation styles must not restore automatic transitions');
console.log('PASS: ahead-of-cut preparation, same-src reuse, no seek chase or outgoing freeze, audio isolation and cancellation. Desktop decoder/paint latency remains manual QA.');
