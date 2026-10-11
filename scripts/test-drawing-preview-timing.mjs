// Source-level hook regression guard; actual playback remains desktop QA.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const source=readFileSync(new URL('../src/app/features/editor/editor_annotations.rs',import.meta.url),'utf8');
assert(source.includes('timing.set((timeline_start_ticks,timeline_end_ticks,source_start_ticks,source_duration_ticks,ticks_per_second))'));
assert(source.includes('*timing.peek()'),'long-lived loop must consume current timing');
const loop=source.slice(source.indexOf('use_future(move || async move'));
assert(loop.includes('annotation_source_ticks('));
assert(!loop.includes('timeline_ticks < timeline_end_ticks'),'do not retain mount-time clip end');
assert(!loop.includes('ticks_per_second.max(1)'),'do not retain mount-time timebase');
console.log('Drawing timing guards passed: current retimed range/source mapping, no stale mount-time timing.');
