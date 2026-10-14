// Native IPC/UI contract regressions; no app launch or network requests.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const source = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const native = source('src-tauri/src/app/commands/editor_captions.rs');
const ui = source('src/app/features/editor/automatic_captions.rs');
assert(!/approve_cloud_audio|credential_target|ai_connection::|Feature::AiEditing/.test(native));
assert(!/approveCloudAudio|approved\(|whisper-1|Transcription model/.test(ui));
assert(native.includes('local_speech::Recognizer::open'));
assert(native.includes('Feature::CreatorTools'));
assert(native.includes('require_current'));
assert(native.includes('job.cancel.load'));
assert(ui.includes('English · On-device transcription'));
assert(ui.includes('Apply captions'));
assert(ui.includes('cancel_editor_captions'));
assert(source('src-tauri/tauri.conf.json').includes('resources/speech/**/*'));
const timeline=source('src/app/features/editor/caption_timeline.rs');
assert(source('src/app/features/editor/editor_timeline.rs').includes('caption_timeline::CaptionTimeline'));
assert(timeline.includes('transcript.segments'));
assert(timeline.includes('ondoubleclick'));
assert(timeline.includes('oncontextmenu'));
assert(timeline.includes('UpdateCaption'));
assert(timeline.includes('SetCaptionTiming'));
assert(timeline.includes('timeline-clip-resize-handle start'));
assert(timeline.includes('timeline-clip-resize-handle end'));
assert(/if selected_clip==id\s*\{\s*span \{class:"timeline-clip-resize-handle start"/.test(timeline));
assert(timeline.includes('onpointercancel'));
const settings=source('src/app/features/editor/element_editor.rs');
assert(settings.includes('RemoveCaption'));
// Captions use the existing clip inspector/menu, outside the timeline's
// click-to-deselect surface; only their form fields are caption-specific.
assert(settings.includes('caption_timeline::CaptionControls'));
assert(settings.includes('title:"Caption settings"'));
assert(settings.includes('fn ClipSettings('));
assert(timeline.includes('element_editor::request_element_menu'));
assert(!timeline.includes('AppDialog'));
assert(!timeline.includes('CaptionTarget'));
assert(!timeline.includes('focus_caption_menu_item'));
assert(!timeline.includes('let mut menu = use_signal'));
assert(!timeline.includes('let mut open = use_signal'));
assert(timeline.includes('element-settings-body'));
const dialog=source('src/app/components/app_dialog.rs');
for (const event of ['onclick', 'ondoubleclick', 'onpointerdown', 'onpointerup']) {
    assert(dialog.includes(`${event}: move |event| event.stop_propagation()`));
}
assert(!timeline.includes('DeleteTranscriptWords'));
assert(!source('src/app/features/editor/editor_tools_panel.rs').includes('class: "editor-transcript-list"'));
assert(native.includes('original_audio_asset'));
assert(native.includes('"microphone.wav"'));
assert(source('src/app/features/editor/narration_creator.rs').includes('Use captions'));
assert(source('src-tauri/src/app/commands/editor_narration.rs').includes('local_speech::VoiceSynth'));
const narration=source('src-tauri/src/app/commands/editor_narration.rs');
assert(narration.includes('caption_track_id'));
assert(narration.includes('segment.start_ticks'));
assert(narration.includes('fit_caption_voice'));
assert(narration.includes('install_caption_voice'));
assert(source('src/app/features/editor/narration_creator.rs').includes('captionTrackId'));
console.log('PASS: captions use local inference, preserve authorization/revision/cancellation, and contain no cloud configuration.');
