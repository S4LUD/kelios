// Reusable application chrome and settings controls.
#[path = "components/info_hint.rs"]
mod info_hint;
use info_hint::{InfoHeading, InfoHint};
#[path = "components/audio_settings.rs"]
mod audio_settings;
#[path = "components/audio_device_refresh.rs"]
mod audio_device_refresh;
#[path = "components/microphone_test.rs"]
mod microphone_test;
#[path = "components/brand_logo.rs"]
mod brand_logo;
#[path = "components/camera_settings.rs"]
mod camera_settings;
#[path = "components/recording_toast.rs"]
mod recording_toast;
#[path = "components/toast.rs"]
mod toast;
#[path = "components/app_dialog.rs"]
mod app_dialog;
#[path = "components/bubble_presence.rs"]
mod bubble_presence;
#[path = "components/settings_select.rs"]
mod settings_select;
#[path = "components/markdown_reply.rs"]
mod markdown_reply;
#[path = "components/settings_slider.rs"]
mod settings_slider;
#[path = "components/color_wheel.rs"]
mod color_wheel;
#[path = "components/dev_recording_settings.rs"]
mod dev_recording_settings;
#[path = "components/feedback_settings.rs"]
mod feedback_settings;
#[path = "components/invisible_notes.rs"]
mod invisible_notes;
#[path="components/recording_utility.rs"]
mod recording_utility;
use recording_utility::{RecordingUtilityHeader,RecordingUtilityOverlayHeader};
#[path = "components/window_chrome.rs"]
mod window_chrome;
#[path = "components/project_name_editor.rs"]
mod project_name_editor;
#[path = "components/workspace_switcher.rs"]
mod workspace_switcher;

// Annotation feature.
#[path = "features/annotations/annotation_overlay.rs"]
mod annotation_overlay;
#[path = "features/annotations/annotation_toolbar.rs"]
mod annotation_toolbar;

// Editor feature.
#[path = "features/editor/editor_annotations.rs"]
mod editor_annotations;
#[path = "features/editor/editor_ai_panel.rs"]
mod editor_ai_panel;
#[path = "features/editor/editor_audio_playback.rs"]
mod editor_audio_playback;
#[path = "features/editor/editor_camera_playback.rs"]
mod editor_camera_playback;
#[path = "features/editor/editor_commands.rs"]
mod editor_commands;
#[path = "features/editor/project_name.rs"]
mod project_name;
#[path = "features/editor/editor_export.rs"]
mod editor_export;
#[path = "features/editor/editor_playback.rs"]
mod editor_playback;
#[path = "features/editor/editor_preview.rs"]
mod editor_preview;
#[path = "features/editor/editor_video_adjustments.rs"]
mod editor_video_adjustments;
#[path = "features/editor/editor_transitions.rs"]
mod editor_transitions;
#[path = "features/editor/editor_timeline.rs"]
mod editor_timeline;
#[path = "features/editor/timeline_selection.rs"]
mod timeline_selection;
#[path = "features/editor/editor_timeline_support.rs"]
mod editor_timeline_support;
#[path = "features/editor/editor_timeline_tracks.rs"]
mod editor_timeline_tracks;
#[path = "features/editor/story_guide_timeline.rs"]
mod story_guide_timeline;
#[path = "features/editor/timeline_thumbnails.rs"]
mod timeline_thumbnails;
#[path = "features/editor/canvas_background.rs"]
mod canvas_background;
#[path = "features/editor/canvas_framing.rs"]
mod canvas_framing;
#[path = "features/editor/canvas_reels.rs"]
mod canvas_reels;
#[path = "features/editor/canvas_follow.rs"]
mod canvas_follow;
#[path = "features/editor/caption_timeline.rs"]
mod caption_timeline;
#[path = "features/editor/editor_tools_panel.rs"]
mod editor_tools_panel;
#[path = "features/editor/element_editor.rs"]
mod element_editor;
#[path = "features/editor/automatic_captions.rs"]
mod automatic_captions;
#[path = "features/editor/ai_workflows.rs"]
mod ai_workflows;
#[path = "features/editor/ai_visual_context.rs"]
mod ai_visual_context;
#[path = "features/editor/batch_export.rs"]
mod batch_export;
#[path = "features/editor/voice_enhancement.rs"]
mod voice_enhancement;
#[path = "features/editor/narration_creator.rs"]
mod narration_creator;
#[path = "components/microphone_sample_player.rs"]
mod creator_audio_player;
#[path = "features/editor/editor_video_slot.rs"]
mod editor_video_slot;
#[path = "features/editor/preview_canvas.rs"]
mod preview_canvas;

// Recorder feature.
#[path = "features/recorder/recorder_actions.rs"]
mod recorder_actions;
#[path = "features/recorder/recorder_modes.rs"]
mod recorder_modes;
#[path = "features/recorder/recorder_overview.rs"]
mod recorder_overview;
#[path = "features/recorder/recording_controls.rs"]
mod recording_controls;
#[path = "features/recorder/camera_controls.rs"]
mod camera_controls;
#[path = "features/recorder/camera_appearance_views.rs"]
mod camera_appearance_views;
#[path = "features/recorder/camera_zoom.rs"]
mod camera_zoom;
#[path = "features/recorder/camera_avatar.rs"]
mod camera_avatar;
#[path = "features/recorder/avatar_framing.rs"]
mod avatar_framing;
#[path = "features/recorder/recording_settings.rs"]
mod recording_settings;

// Full-window application screens.
#[path = "screens/editor_window.rs"]
mod editor_window;
#[path = "screens/overlays.rs"]
mod overlays;
#[path = "screens/project_picker.rs"]
mod project_picker;
#[path = "screens/projects_screen.rs"]
mod projects_screen;
#[path = "components/project_selection.rs"]
mod project_selection;
#[path = "screens/recorder_screen.rs"]
mod recorder_screen;
#[path = "screens/settings_screen.rs"]
mod settings_screen;
#[path = "screens/source_picker.rs"]
mod source_picker;
#[path = "screens/teleprompter.rs"]
mod teleprompter;
#[path = "screens/live_transcript.rs"]
mod live_transcript;
use live_transcript::{LiveTranscriptScreen,LiveTranscriptOverlay,LiveTranscriptUtility};
#[path = "screens/area_selection.rs"]
mod area_selection;

// Shared state and data-transfer models.
#[path = "state/models.rs"]
mod models;
#[path = "state/preferences.rs"]
mod preferences;

// Side-effect-free formatting and browser runtime helpers.
#[path = "utils/formatting.rs"]
mod formatting;
#[path = "utils/runtime.rs"]
mod runtime;

use audio_settings::AudioSettings;
use brand_logo::KeliosLogo;
use camera_settings::CameraSettings;
use editor_commands::*;
use editor_ai_panel::EditorAiPanel;
use editor_export::EditorExportControl;
use editor_playback::*;
use editor_preview::EditorPreview;
use editor_timeline::TimelineView;
use editor_tools_panel::EditorToolsPanel;
use editor_video_slot::EditorVideoSlot;
use editor_window::EditorWindow;
use formatting::*;
use models::*;
use overlays::auxiliary_window;
use preferences::{PreferenceSignals, PreferencesLoader};
use preview_canvas::{
    CameraFrameArgs, CapturePreviewArgs, blit_capture_preview, blit_rgba_frame,
    capture_preview_canvas_id,
};
use project_picker::ProjectPicker;
use projects_screen::ProjectsScreen;
use recorder_actions::{RecorderActionState, start_recording};
use recorder_modes::RecorderModeBar;
use recorder_overview::{RecorderOverview, RecorderStats};
use recorder_screen::RecorderScreen;
use recording_controls::{CameraControlsMenu, MicrophoneControlsMenu, RecordingControls, RecordingDeleteConfirmation};
use recording_settings::RecordingSettings;
use recording_toast::RecordingToast;
use toast::{AppToast, ErrorToast};
use app_dialog::AppDialog;
use runtime::{
    Stylesheets, ack_command, complete_startup, next_animation_frame,
    prefers_reduced_motion, set_cursor_suppressed, sleep_ms,
};
use settings_screen::SettingsScreen;
use settings_select::{DropdownCheck,SettingsSelect};
use markdown_reply::MarkdownReply;
use settings_slider::{SettingsSlider,SettingsValueSlider,SliderValueFormat};
use invisible_notes::{InvisibleNotesOverlay, InvisibleNotesScreen, InvisibleNotesUtility};
use source_picker::SourcePicker;
use teleprompter::{TeleprompterOverlay, TeleprompterScreen};
use area_selection::AreaSelectionOverlay;
use window_chrome::WindowChrome;
use workspace_switcher::{
    WorkspaceSwitcher, WorkspaceTransition,
};
