# Settings vs Recording vs Floating Controls — Codebase Ground Truth

This document is derived from the whole codebase, no guessing. All paths are relative to repo root.

## 1. Settings-only — main window, locked during recording

All in `src/app.rs:447-484`, all buttons use `disabled: busy() || recording`:

### `src/app/recording_settings.rs:24-219` — `Recording`
* `Capture target` picker + `source-picker-dialog` with live `get_capture_target_preview` canvases — `recording_settings.rs:38-117`
* `Output format` `MP4/MKV` — `:118-136`
* `Frame rate` `Auto/24/30/60` — `:137-167`
* `Save separate media tracks On/Off` — `:168-193`, passed once as `StartArgs.separate_media` in `src/app/recorder_actions.rs:81`
* `Live recording preview On/Off` — `:194-219`, passed once as `StartArgs.live_preview`, only evaluated at `src-tauri/src/app/recording.rs:160-164` (`show_recording_preview` vs `hide_recording_preview`). No mid-recording toggle command exists.

### `src/app/audio_settings.rs:28-233` — `Audio`
* `Microphone On/Off`, `Mic source` select, `Microphone volume 0-200%`, `Voice processing Off/Standard/Studio` — `:35-150`
* `System audio On/Off`, `System audio source`, `System audio volume` — `:151-232`
* `Mic level` / `System audio level` meters are display-only, still poll `get_mic_level` / `get_system_level` during recording via `src/app.rs:204-308` + `src-tauri/src/app/controls.rs:177-222`, but inputs locked.
* All snapshotted once into `StartArgs{mic,system,mic_device,system_device,mic_gain,system_gain,voice_processing}` in `recorder_actions.rs:68-84` → `EngineConfig{audio_mic,audio_system,...}` in `recording.rs:117-142`. `configure_mic_meter` explicitly pauses idle meter during recording: `controls.rs:151-174,191-210`.

### `src/app/camera_settings.rs:73-183` — `Camera`
* `Camera Off/System default/specific` — `:81-106`
* `Camera background Off/Blur/Color/Image…` (`set_camera_background` / `choose_camera_background`) — `:107-145`, backend `src-tauri/src/app/camera.rs:182-224` has no recording guard, but UI locks it.
* `Camera corner Auto/TL/TR/BL/BR` — `:146-182`, passed once as `StartArgs.corner`, sampled at `recording.rs:86-107` for initial `CameraPlacement`.

### Rail
* `src/app/recorder_rail.rs:32-40` — `Settings` / `Help` are `editor-rail-placeholder` with `aria_disabled=true`, non-functional.

> Main window itself is removed during recording in release: `minimize_main_for_recording()` + `set_skip_taskbar(true)` in `src-tauri/src/app/workspace.rs:88-99`, restored in `restore_main_after_recording():103-111`. `DISABLE_RECORDING_UI_HIDING=cfg!(debug_assertions)` in `bubble_window.rs:122` keeps it visible only in dev.

## 2. Still accessible while recording — not in settings panels

### Main `RecorderOverview` (`src/app/recorder_overview.rs:22-76`)
* `Start recording` enabled only when `!recording`; `Pause/Resume recording` + `Stop recording` enabled only when `recording` (`disabled: busy() || !recording`).
* Read-only `Elapsed/Frames/Dropped/Zoom` stats + `REC·FPS/PAUSED` badge + `F6→1.5×, F7→2.5×, Shift+F8→4×` hint — `:78-99`.

### Global zoom hotkeys (`crates/kelios-hotkeys/src/windows.rs:48-60`, `macos.rs:40-63`)
* `F6/F7/Shift+F8` → engine `handle.zoom.{active,scale,preset_id}`, surfaced in `src-tauri/src/app/frames.rs:113-115` → `StatusInfo.zoom_*`. No settings UI for this.

## 3. Along with floating controls — capture-excluded `alwaysOnTop` windows in `src-tauri/tauri.conf.json:26-111`

### A. `recording-controls` (`/#controls`, `394×64`) — `src/app/overlays.rs:116-259`, shown by `workspace.rs:113-143` at start, hidden at `recording.rs:213-215`
* Drag pill (`start_recording_controls_drag`, `controls.rs:1-10`) + `elapsed` + `recording-dot/paused`
* `Mic mute/unmute` — `overlays.rs:195-223` → `set_recording_microphone_muted` (`controls.rs:91-103` → `EngineHandle::set_microphone_muted` in `crates/kelios-engine/src/control.rs:168-177`, writes silence). Disabled if `!mic_enabled`.
* `Draw on screen/Finish drawing` (`Pencil`) — `:224-243` → `toggle_annotation_mode`
* `Pause/Resume`, `Stop` — `:244-255` → `pause_recording/resume_recording/stop_recording` (`controls.rs:67-88`, `recording.rs:187-237`)
* All gated by `disabled: control_busy() || !current.recording`.

### B. `cam-bubble` (`/#bubble`) — `overlays.rs:323-439`
* Live `get_camera_frame` preview, draggable (`data-tauri-drag-region`).
* `Minus/Plus` resize (`resize_camera_bubble`) + `Circle/RectangleHorizontal` shape (`toggle_camera_shape`) + `Ellipsis/X` menu — `:378-435`, backend `bubble_window.rs:292-334` + `record_camera_layout_change():57-74` → `update_external_camera_layout()` (`control.rs:179-191`).
* Caveat: `set_bubble_controls_visible(false)` at `recording.rs:67` + `assets/overlays.css:230: .bubble-recording .bubble-controller{display:none}` hides that controller in release recording (visible in dev via `DISABLE_RECORDING_UI_HIDING`). Idle size/controller height logic in `bubble_layout.rs:25-33`.

### C. `annotation-overlay` (`/#annotations`, fullscreen) — `annotation_window.rs:1-29`, `overlays.rs:12-24`
* Only valid while recording: `toggle_annotation_mode` errors `annotations are available only while recording` (`annotation_window.rs:32-35`).
* Toolbar when `annotation_active` (`annotation_overlay.rs:216-226` + `annotation_toolbar.rs:24-82`): `Pen/Highlighter/Line/Arrow/Rectangle/Ellipse/Eraser`, thickness `Thin(3)/Medium(6)/Thick(10)`, 5 `COLORS`, `Undo/Redo/Clear/Finish`, `Esc/Ctrl+Z` handling. Engine-baked via `set_annotation_scene` (`annotation_window.rs:91-115`), capture-excluded to avoid double-draw.

### D. `recording-preview` (`/#recording-preview`) — `overlays.rs:261-321`
* `get_recording_preview_frame` canvas, only if `live_preview==true` at start. Drag surface only, no controls.

### E. `countdown-overlay` (`/#countdown`, fullscreen) — `overlays.rs:63-114`, `recorder_actions.rs:30-62`, `controls.rs:12-64`
* `3→1` + `Skip countdown` (`skip_countdown`), shown before `start_recording`.
