use super::*;

const EDITOR_TOOL_TABS: [(&str, &str); 7] = [
    ("media", "Media"),
    ("captions", "Captions"),
    ("audio", "Audio"),
    ("elements", "Elements"),
    ("canvas", "Canvas"),
    ("enhance", "Enhance"),
    ("history", "History"),
];

#[derive(Clone, PartialEq)]
struct HistoryRestoreRequest {
    undo: bool,
    steps: usize,
    label: String,
}

fn tool_icon(tool: &str) -> Element {
    match tool {
        "captions" => rsx! { Captions { size: 18, stroke_width: 2 } },
        "audio" => rsx! { AudioLines { size: 18, stroke_width: 2 } },
        "elements" => rsx! { Image { size: 18, stroke_width: 2 } },
        "canvas" => rsx! { Scan { size: 18, stroke_width: 2 } },
        "enhance" => rsx! { SlidersHorizontal { size: 18, stroke_width: 2 } },
        "history" => rsx! { Clock3 { size: 18, stroke_width: 2 } },
        _ => rsx! { Clapperboard { size: 18, stroke_width: 2 } },
    }
}

fn tool_description(tool: &str) -> &'static str {
    match tool {
        "captions" => "Import, correct, and show timed captions in the video.",
        "audio" => "Add music, sound effects, and additional audio tracks.",
        "elements" => "Add shapes, stickers, images, and visual overlays.",
        _ => "Imported video, images, and recordings will appear here.",
    }
}

#[component]
pub(super) fn EditorToolsPanel(
    active_tool: Signal<String>,
    video_adjustment_draft: Signal<Option<kelios_project::VideoAdjustments>>,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    selected_clip: Signal<String>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
    on_collapse: EventHandler<()>,
) -> Element {
    let mut active_tool = active_tool;
    use_effect(move || {
        let _selected_tool = active_tool();
        #[cfg(target_arch = "wasm32")]
        if let Some(body) = web_sys::window().and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("editor-tools-body")) {
            body.set_scroll_top(0);
        }
    });
    let mut canvas_padding_preview = use_signal(|| None::<u8>);
    let mut canvas_padding_dragging = use_signal(|| false);
    use_effect(move || {
        let padding = session.read().as_ref().map(|active| active.project.output_canvas.padding_percent);
        if canvas_padding_preview().is_some() && !canvas_padding_dragging()
            && (canvas_padding_preview() == padding || editor_commands::editor_idle_revision().is_some()) {
            canvas_padding_preview.set(None);
        }
    });
    let mut history_state = use_signal(EditorHistoryState::default);
    let mut pending_history_restore = use_signal(|| None::<HistoryRestoreRequest>);
    use_future(move || async move {
        loop {
            if active_tool() == "history"
                && let Ok(history) = serde_wasm_bindgen::from_value::<EditorHistoryState>(
                    invoke("get_editor_history_state", JsValue::UNDEFINED).await,
                )
            {
                history_state.set(history);
            }
            sleep_ms(300).await;
        }
    });
    let active_label = EDITOR_TOOL_TABS
        .iter()
        .find(|(value, _)| *value == active_tool())
        .map(|(_, label)| *label)
        .unwrap_or("Media");
    let history = history_state();
    let transcript = session
        .read()
        .as_ref()
        .and_then(|active| active.project.transcripts.first().cloned());

    rsx! {
        aside { class: "editor-tools-panel", aria_label: "Editor library",
            creator_tools::CreatorTools {session,can_undo,can_redo,playing,playhead_seconds}
            nav { class: "editor-tools-tabs", aria_label: "Editor tools",
                for (value, label) in EDITOR_TOOL_TABS {
                    button {
                        class: if active_tool() == value { "active" } else { "" },
                        aria_pressed: active_tool() == value,
                        title: "{label}",
                        onclick: move |_| {
                            if active_tool() == value { on_collapse.call(()); }
                            else { active_tool.set(String::from(value)); }
                        },
                        {tool_icon(value)}
                        span { "{label}" }
                    }
                }
            }
            section { class: "editor-tools-content", aria_live: "polite",
                header {
                    h2 { "{active_label}" }
                    button {
                        class: "editor-panel-collapse",
                        title: "Close editor tools",
                        aria_label: "Close editor tools panel",
                        onclick: move |_| on_collapse.call(()),
                        PanelLeftClose { size: 17, stroke_width: 2 }
                    }
                }
                div { id: "editor-tools-body", class: "editor-tools-body",
                if active_tool() == "captions" {
                    TranscriptEditorPanel {
                        transcript,
                        session,
                        busy,
                        error,
                        can_undo,
                        can_redo,
                        playing,
                        playhead_seconds,
                    }
                } else if matches!(active_tool().as_str(), "media" | "audio") {
                    if active_tool()=="audio" {voice_enhancement::VoiceEnhancement {session,can_undo,can_redo}}
                    EditorAssetLibrary {
                        kind: active_tool(),
                        session,
                        busy,
                        error,
                        can_undo,
                        can_redo,
                        playhead_seconds,
                        selected_clip,
                    }
                } else if active_tool() == "elements" {
                    EditorElementsPanel {
                        session,
                        busy,
                        error,
                        can_undo,
                        can_redo,
                        playhead_seconds,
                        selected_clip,
                    }
                } else if active_tool() == "enhance" {
                    editor_video_adjustments::VideoAdjustmentPanel {
                        session, draft: video_adjustment_draft, busy, error, can_undo, can_redo,
                    }
                } else if active_tool() == "canvas" {
                    if let Some(active) = session.read().as_ref() {
                        {
                            let canvas = active.project.output_canvas;
                            let shown_padding = canvas_padding_preview().unwrap_or(canvas.padding_percent);
                            rsx! { div { class: "editor-canvas-panel",
                                p { "Frame, background, and spacing. Canvas adds space without shrinking the video; exports may have larger dimensions." }
                                div { class: "editor-canvas-aspects",
                                    for (aspect, label) in [
                                        (kelios_project::OutputAspect::Source, "Source"),
                                        (kelios_project::OutputAspect::Wide, "16:9"),
                                        (kelios_project::OutputAspect::Square, "1:1"),
                                        (kelios_project::OutputAspect::Portrait, "9:16"),
                                    ] {
                                        button {
                                            class: if canvas.aspect == aspect { "selected" } else { "" },
                                            aria_pressed: canvas.aspect == aspect,
                                            onclick: move |_| submit_editor_edit(
                                                EditOperation::PatchOutputCanvas { aspect: Some(aspect), background_rgb: None, padding_percent: None },
                                                session, busy, error, can_undo, can_redo,
                                            ),
                                            "{label}"
                                        }
                                    }
                                }
                                label { class: "editor-canvas-setting",
                                    span { "Background" }
                                    input {
                                        r#type: "color",
                                        value: "#{canvas.background_rgb:06X}",
                                        onchange: move |event| {
                                            if let Ok(rgb) = u32::from_str_radix(event.value().trim_start_matches('#'), 16) {
                                                submit_editor_edit(
                                                    EditOperation::PatchOutputCanvas { aspect: None, background_rgb: Some(rgb), padding_percent: None },
                                                    session, busy, error, can_undo, can_redo,
                                                );
                                            }
                                        }
                                    }
                                }
                                label { class: "editor-canvas-setting",
                                    span { "Padding: {shown_padding}%" }
                                    SettingsSlider {
                                        class: "canvas-padding-slider",
                                        aria_label: "Canvas padding",
                                        disabled: false,
                                        min: 0.0,
                                        max: 20.0,
                                        step: 1.0,
                                        value: f64::from(shown_padding),
                                        oninput: move |value: f64| {
                                            canvas_padding_preview.set(Some(value.round() as u8));
                                            canvas_padding_dragging.set(true);
                                        },
                                        oncommit: move |value: f64| {
                                            canvas_padding_dragging.set(false);
                                            let padding_percent = value.round() as u8;
                                            submit_editor_edit(
                                                EditOperation::PatchOutputCanvas { aspect: None, background_rgb: None, padding_percent: Some(padding_percent) },
                                                session, busy, error, can_undo, can_redo,
                                            );
                                        }
                                    }
                                }
                            } }
                        }
                    }
                } else if active_tool() == "history" {
                    div { class: "editor-history-panel",
                        if history.undo.is_empty() && history.redo.is_empty() {
                            div { class: "editor-history-empty",
                                Clock3 { size: 24, stroke_width: 2 }
                                strong { "No edits yet" }
                                p { "Your project changes will appear here." }
                            }
                        } else {
                            div { class: "editor-history-list",
                                if !history.undo.is_empty() {
                                    p { class: "editor-history-section-label", "Applied" }
                                    for (index, entry) in history.undo.iter().rev().enumerate() {
                                        {
                                            let label = entry.label.clone();
                                            let steps = index + 1;
                                            rsx! { button {
                                            class: if index == 0 { "editor-history-entry latest" } else { "editor-history-entry" },
                                            disabled: busy(),
                                            title: "Undo through this change",
                                            onclick: move |_| pending_history_restore.set(Some(HistoryRestoreRequest {
                                                undo: true,
                                                steps,
                                                label: label.clone(),
                                            })),
                                            span { class: "editor-history-marker" }
                                            div {
                                                strong { "{entry.label}" }
                                                small { if index == 0 { "Tap to undo" } else { "Undo through this change" } }
                                            }
                                        } }
                                        }
                                    }
                                }
                                if !history.redo.is_empty() {
                                    p { class: "editor-history-section-label", "Undone" }
                                    for (index, entry) in history.redo.iter().rev().enumerate() {
                                        {
                                            let label = entry.label.clone();
                                            let steps = index + 1;
                                            rsx! { button { class: "editor-history-entry undone",
                                            disabled: busy(),
                                            title: "Redo through this change",
                                            onclick: move |_| pending_history_restore.set(Some(HistoryRestoreRequest {
                                                undo: false,
                                                steps,
                                                label: label.clone(),
                                            })),
                                            span { class: "editor-history-marker" }
                                            div {
                                                strong { "{entry.label}" }
                                                small { "Tap to redo" }
                                            }
                                        } }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if let Some(request) = pending_history_restore() {
                        div { class: "editor-history-confirm-layer",
                            button {
                                class: "editor-history-confirm-backdrop",
                                aria_label: "Cancel history restore",
                                onclick: move |_| pending_history_restore.set(None),
                            }
                            section {
                                class: "editor-history-confirm",
                                role: "alertdialog",
                                aria_modal: "true",
                                h3 { if request.undo { "Undo changes?" } else { "Redo changes?" } }
                                p {
                                    if request.steps == 1 {
                                        if request.undo {
                                            "Undo “{request.label}”?"
                                        } else {
                                            "Redo “{request.label}”?"
                                        }
                                    } else if request.undo {
                                        {format!(
                                            "Undo “{}” and {} newer changes?",
                                            request.label,
                                            request.steps - 1,
                                        )}
                                    } else {
                                        {format!(
                                            "Redo “{}” and {} earlier undone changes?",
                                            request.label,
                                            request.steps - 1,
                                        )}
                                    }
                                }
                                div { class: "editor-history-confirm-actions",
                                    button {
                                        onclick: move |_| pending_history_restore.set(None),
                                        "Cancel"
                                    }
                                    button {
                                        class: "confirm",
                                        onclick: move |_| {
                                            pending_history_restore.set(None);
                                            submit_editor_history_restore(
                                                request.undo,
                                                request.steps,
                                                EditorHistoryRestoreSignals {
                                                    session,
                                                    busy,
                                                    error,
                                                    can_undo,
                                                    can_redo,
                                                    selected_clip,
                                                },
                                            );
                                        },
                                        if request.undo { "Undo" } else { "Redo" }
                                    }
                                }
                            }
                        }
                    }
                } else {
                    div { class: "editor-tools-empty",
                        span { class: "editor-tools-empty-icon", aria_hidden: "true",
                            {tool_icon(&active_tool())}
                        }
                        strong { "No {active_label.to_lowercase()} yet" }
                        p { "{tool_description(&active_tool())}" }
                        span { class: "editor-tools-coming-soon", "Coming soon" }
                    }
                }
                }
            }
        }
    }
}

#[component]
fn EditorElementsPanel(
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    playhead_seconds: Signal<f64>,
    selected_clip: Signal<String>,
) -> Element {
    let mut new_text = use_signal(String::new);
    let import_busy = use_signal(|| false);
    let create_busy = use_signal(|| false);
    let ticks_per_second = session
        .read()
        .as_ref()
        .map(|active| active.project.timebase.ticks_per_second)
        .unwrap_or(kelios_project::TIMELINE_TICKS_PER_SECOND);
    let selected = session.read().as_ref().and_then(|active| {
        active
            .project
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Stickers)
            .and_then(|track| track.clips.iter().find(|clip| clip.id == selected_clip()))
            .cloned()
    });
    let image_assets = session
        .read()
        .as_ref()
        .map(|active| {
            let placed_elements = active
                .project
                .tracks
                .iter()
                .filter(|track| track.kind == TrackKind::Stickers)
                .flat_map(|track| track.clips.iter().map(|clip| clip.asset_id.as_str()))
                .collect::<std::collections::HashSet<_>>();
            active
                .project
                .assets
                .iter()
                .filter(|asset| {
                    let legacy_generated_shape = !asset.is_element
                        && asset
                            .relative_path
                            .rsplit('/')
                            .next()
                            .is_some_and(|name| name.starts_with("element-"));
                    asset.kind == AssetKind::Image
                        && asset.display_name.is_some()
                        && (asset.is_element || placed_elements.contains(asset.id.as_str()))
                        && !asset.generated
                        && !legacy_generated_shape
                })
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let asset_paths = session
        .read()
        .as_ref()
        .map(|active| active.asset_paths.clone())
        .unwrap_or_default();
    let playhead_ticks = move || {
        (playhead_seconds().max(0.0) * f64::from(ticks_per_second)).round() as u64
    };
    rsx! {
        div { class: "editor-elements-panel",
            div { class: "editor-element-actions",
                button {
                    class: "app-primary-action editor-panel-primary-action",
                    disabled: import_busy(),
                    onclick: move |_| submit_editor_asset_import("elements", session, import_busy, error, can_undo, can_redo),
                    Plus { size: 15, stroke_width: 2 }
                    "Import image"
                }
            }
            p { class: "editor-library-section-label", "Text" }
            div { class: "editor-text-element-create",
                input {
                    r#type: "text",
                    maxlength: "80",
                    aria_label: "Text overlay",
                    placeholder: "Title or label…",
                    value: "{new_text}",
                    oninput: move |event| new_text.set(event.value()),
                }
                button {
                    class: "app-primary-action",
                    disabled: create_busy() || new_text().trim().is_empty(),
                    onclick: move |_| submit_editor_element_create(
                        String::from("text"), playhead_ticks(), Some(new_text()), None,
                        session, create_busy, error, can_undo, can_redo,
                    ),
                    "Add text"
                }
            }
            p { class: "editor-library-section-label", "Shapes & stickers" }
            div { class: "editor-element-presets",
                for (kind, label) in [("rectangle", "Rectangle"), ("circle", "Circle"), ("arrow", "Arrow"), ("star", "Star"), ("callout", "Callout")] {
                    button {
                        disabled: create_busy(),
                        onclick: move |_| submit_editor_element_create(String::from(kind), playhead_ticks(), None, None, session, create_busy, error, can_undo, can_redo),
                        span { class: "editor-element-glyph editor-element-glyph-{kind}" }
                        "{label}"
                    }
                }
            }
            if !image_assets.is_empty() {
                p { class: "editor-library-section-label", "Images" }
                div { class: "editor-element-library",
                    for asset in image_assets {
                        {
                            let id = asset.id.clone();
                            let name = asset.display_name.clone().unwrap_or_else(|| String::from("Image"));
                            let thumbnail = asset_paths.iter().find(|path| path.asset_id == asset.id).and_then(|path| path.thumbnail_path.clone());
                            rsx! { button {
                                class: "editor-element-library-card",
                                disabled: false,
                                title: "Add {name} at playhead",
                                onclick: move |_| submit_editor_edit(EditOperation::AddAssetToTimeline {
                                    asset_id: id.clone(),
                                    timeline_start_ticks: playhead_ticks(),
                                    as_element: true,
                                }, session, busy, error, can_undo, can_redo),
                                if let Some(path) = thumbnail { img { src: "{convert_file_src(&path)}", alt: "" } }
                                span { "{name}" }
                            } }
                        }
                    }
                }
            }
            if let Some(clip) = selected {
                {
                    let selected_text = session.read().as_ref().and_then(|active| active.project.assets.iter()
                        .find(|asset| asset.id == clip.asset_id && asset.generated)
                        .and_then(|asset| asset.display_name.as_deref())
                        .and_then(|name| name.strip_prefix("Text: "))
                        .map(str::to_owned));
                    rsx! { ElementControls {
                        key: "{clip.id}",
                        clip,
                        selected_text,
                        session, busy, error, can_undo, can_redo
                    } }
                }
            } else {
                p { class: "editor-panel-hint", "Select an element on the timeline to position or animate it." }
            }
        }
    }
}

#[component]
fn ElementControls(
    clip: TimelineClip,
    selected_text: Option<String>,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
) -> Element {
    let initial_text = selected_text.clone().unwrap_or_default();
    let text_busy = use_signal(|| false);
    let mut text_draft = use_signal(move || initial_text);
    let visual = clip.visual;
    let clip_duration = clip.duration_ticks;
    rsx! { section { class: "editor-element-controls",
        h3 { "Selected element" }
        if selected_text.is_some() {
            div { class: "editor-text-element-edit",
                input {
                    r#type: "text",
                    maxlength: "80",
                    aria_label: "Edit text overlay",
                    value: "{text_draft}",
                    oninput: move |event| text_draft.set(event.value()),
                }
                button {
                    disabled: text_busy() || text_draft().trim().is_empty(),
                    onclick: {
                        let clip_id = clip.id.clone();
                        move |_| submit_editor_element_create(
                            String::from("text"), 0, Some(text_draft()), Some(clip_id.clone()),
                            session, text_busy, error, can_undo, can_redo,
                        )
                    },
                    "Update text"
                }
            }
        }
        for (label, property, value, min, max, step) in [
            ("Horizontal", "x", visual.position_x_milli, -1000, 1000, 10),
            ("Vertical", "y", visual.position_y_milli, -1000, 1000, 10),
            ("Scale", "scale", i32::from(visual.scale_milli), 100, 3000, 10),
            ("Rotation", "rotation", visual.rotation_milli_degrees / 1000, -180, 180, 1),
            ("Opacity", "opacity", i32::from(visual.opacity_milli), 0, 1000, 10),
        ] {
            {
                let clip_id = clip.id.clone();
                rsx! { label {
                span { "{label}" small { "{value}" } }
                SettingsSlider { class: "editor-adjustment-slider", aria_label: label.to_owned(), min: min as f64, max: max as f64, step: step as f64, value: value as f64, disabled: false,
                    oninput: move |_value: f64| {},
                    oncommit: move |value: f64| {
                        let value = value.round() as i32;
                        let mut next = visual;
                        match property {
                            "x" => next.position_x_milli = value,
                            "y" => next.position_y_milli = value,
                            "scale" => next.scale_milli = value as u16,
                            "rotation" => next.rotation_milli_degrees = value * 1000,
                            _ => next.opacity_milli = value as u16,
                        }
                        submit_element_visual_edit(clip_id.clone(), clip_duration, visual, next, EditorElementSignals { session, busy, error, can_undo, can_redo });
                    }
                }
            } }
            }
        }
        p { class: "editor-library-section-label", "Entrance" }
        div { class: "editor-choice-grid",
            for (animation, label) in [(ElementAnimation::None, "None"), (ElementAnimation::Fade, "Fade"), (ElementAnimation::Scale, "Scale"), (ElementAnimation::SlideUp, "Slide up")] {
                {
                    let clip_id = clip.id.clone();
                    rsx! { button { class: if visual.entrance_animation == animation { "active" } else { "" }, onclick: move |_| { let mut next = visual; next.entrance_animation = animation; submit_element_visual_edit(clip_id.clone(), clip_duration, visual, next, EditorElementSignals { session, busy, error, can_undo, can_redo }); }, "{label}" } }
                }
            }
        }
        p { class: "editor-library-section-label", "Exit" }
        div { class: "editor-choice-grid",
            for (animation, label) in [(ElementAnimation::None, "None"), (ElementAnimation::Fade, "Fade"), (ElementAnimation::Scale, "Scale"), (ElementAnimation::SlideUp, "Slide up")] {
                {
                    let clip_id = clip.id.clone();
                    rsx! { button { class: if visual.exit_animation == animation { "active" } else { "" }, onclick: move |_| { let mut next = visual; next.exit_animation = animation; submit_element_visual_edit(clip_id.clone(), clip_duration, visual, next, EditorElementSignals { session, busy, error, can_undo, can_redo }); }, "{label}" } }
                }
            }
        }
        label {
            span { "Animation duration" small { "{visual.animation_duration_ticks / 1000}ms" } }
            SettingsSlider { class: "editor-adjustment-slider", aria_label: "Animation duration", min: 100.0, max: 1000.0, step: 50.0, value: (visual.animation_duration_ticks / 1000) as f64, disabled: false,
                oninput: move |_value: f64| {},
                oncommit: { let clip_id = clip.id.clone(); move |value: f64| { let mut next = visual; next.animation_duration_ticks = value.round() as u64 * 1000; submit_element_visual_edit(clip_id.clone(), clip_duration, visual, next, EditorElementSignals { session, busy, error, can_undo, can_redo }); } }
            }
        }
    } }
}

struct EditorElementSignals {
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
}

fn submit_element_visual_edit(
    clip_id: String,
    clip_duration: u64,
    previous: kelios_project::VisualAdjustment,
    mut next: kelios_project::VisualAdjustment,
    signals: EditorElementSignals,
) {
    let EditorElementSignals { session, busy, error, can_undo, can_redo } = signals;
    next.animation_duration_ticks = next.animation_duration_ticks.min(clip_duration);
    submit_editor_edit(
        EditOperation::PatchElementVisual {
            clip_id,
            patch: kelios_project::ElementVisualPatch::between(previous, next),
        },
        session,
        busy,
        error,
        can_undo,
        can_redo,
    );
}

#[component]
fn EditorAssetLibrary(
    kind: String,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    playhead_seconds: Signal<f64>,
    selected_clip: Signal<String>,
) -> Element {
    let audio = kind == "audio";
    let import_busy = use_signal(|| false);
    let assets = session
        .read()
        .as_ref()
        .map(|active| {
            let placed_elements = active
                .project
                .tracks
                .iter()
                .filter(|track| track.kind == TrackKind::Stickers)
                .flat_map(|track| track.clips.iter().map(|clip| clip.asset_id.as_str()))
                .collect::<std::collections::HashSet<_>>();
            active
                .project
                .assets
                .iter()
                .filter(|asset| {
                    let legacy_generated_shape = asset.kind == AssetKind::Image
                        && asset
                            .relative_path
                            .rsplit('/')
                            .next()
                            .is_some_and(|name| name.starts_with("element-"));
                    if audio {
                        asset.kind == AssetKind::Audio
                            && asset.display_name.is_some()
                    } else {
                        matches!(asset.kind, AssetKind::Video | AssetKind::Image)
                            && asset.display_name.is_some()
                            && !asset.is_element
                            && !asset.generated
                            && !legacy_generated_shape
                            && !placed_elements.contains(asset.id.as_str())
                    }
                })
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let asset_paths = session
        .read()
        .as_ref()
        .map(|active| active.asset_paths.clone())
        .unwrap_or_default();
    let selected_audio = session.read().as_ref().and_then(|active| {
        active
            .project
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .find(|clip| {
                clip.id == selected_clip()
                    && active.project.clip_has_audio(&clip.id)
            })
            .cloned()
    });
    rsx! {
        div { class: "editor-asset-library",
            button {
                class: "app-primary-action editor-panel-primary-action",
                disabled: import_busy(),
                onclick: move |_| submit_editor_asset_import(
                    if audio { "audio" } else { "media" },
                    session,
                    import_busy,
                    error,
                    can_undo,
                    can_redo,
                ),
                Plus { size: 16, stroke_width: 2 }
                if audio { "Import audio" } else { "Import media" }
            }
            if assets.is_empty() {
                div { class: "editor-tools-empty",
                    span { class: "editor-tools-empty-icon", aria_hidden: "true",
                        if audio { AudioLines { size: 18, stroke_width: 2 } } else { Clapperboard { size: 18, stroke_width: 2 } }
                    }
                    strong { if audio { "No audio yet" } else { "No media yet" } }
                    p { if audio { "Import music, voiceovers, or sound effects." } else { "Import videos or images, then place them at the playhead." } }
                }
            } else {
                div { class: "editor-asset-list",
                    for asset in assets {
                        {
                            let asset_id = asset.id.clone();
                            let name = asset.display_name.clone().unwrap_or_else(|| String::from("Imported media"));
                            let thumbnail = asset_paths.iter().find(|path| path.asset_id == asset.id).and_then(|path| path.thumbnail_path.clone());
                            let duration = asset.duration_ticks as f64 / f64::from(kelios_project::TIMELINE_TICKS_PER_SECOND);
                            rsx! { article { class: "editor-asset-card",
                                div { class: "editor-asset-preview",
                                    if let Some(path) = thumbnail {
                                        img { src: "{convert_file_src(&path)}", alt: "" }
                                    } else {
                                    AudioLines { size: 22, stroke_width: 2 }
                                    }
                                }
                                div { class: "editor-asset-meta",
                                    strong { title: "{name}", "{name}" }
                                    small { "{fmt_duration((duration * 1000.0) as u64)}" }
                                }
                                button {
                                    class: "editor-asset-add",
                                    title: if audio { "Add at playhead" } else { "Add to video track" },
                                    aria_label: if audio { "Add {name} at playhead" } else { "Add {name} to video track" },
                                    disabled: false,
                                    onclick: move |_| {
                                        let operation = if audio {
                                            EditOperation::AddAssetToTimeline {
                                                asset_id: asset_id.clone(),
                                                timeline_start_ticks: (playhead_seconds().max(0.0)
                                                    * f64::from(kelios_project::TIMELINE_TICKS_PER_SECOND)) as u64,
                                                as_element: false,
                                            }
                                        } else {
                                            EditOperation::AppendAssetToVideoTrack {
                                                asset_id: asset_id.clone(),
                                            }
                                        };
                                        submit_editor_edit(
                                            operation, session, busy, error, can_undo, can_redo,
                                        );
                                    },
                                    Plus { size: 15, stroke_width: 2 }
                                }
                            } }
                        }
                    }
                }
            }
            if audio && let Some(clip) = selected_audio {
                {
                    let clip_id = clip.id.clone();
                    let gain = clip.audio.gain_milli;
                    let fade_in_ms = clip.audio.fade_in_ticks / 1_000;
                    let fade_out_ms = clip.audio.fade_out_ticks / 1_000;
                    let duration_ms = clip.duration_ticks / 1_000;
                    let fade_in_clip_id = clip.id.clone();
                    let fade_out_clip_id = clip.id.clone();
                    rsx! { section { class: "editor-audio-controls",
                        h3 { "Selected clip" }
                        label {
                            span { "Volume" small { "{gain / 10}%" } }
                            SettingsSlider { class: "editor-adjustment-slider", aria_label: "Selected audio volume", min: 0.0, max: 2000.0, step: 10.0, value: f64::from(gain), disabled: false,
                                oninput: move |_value: f64| {},
                                oncommit: move |value: f64| submit_editor_edit(EditOperation::SetAudio {
                                    clip_id: clip_id.clone(), gain_milli: value.round() as u16, muted: false,
                                }, session, busy, error, can_undo, can_redo),
                            }
                        }
                        label {
                            span { "Fade in" small { "{fade_in_ms as f64 / 1000.0:.1}s" } }
                            SettingsSlider { class: "editor-adjustment-slider", aria_label: "Fade in", min: 0.0, max: duration_ms.saturating_sub(fade_out_ms) as f64, step: 100.0, value: fade_in_ms as f64, disabled: false,
                                oninput: move |_value: f64| {},
                                oncommit: move |value: f64| submit_editor_edit(EditOperation::PatchAudioFades {
                                    clip_id: fade_in_clip_id.clone(), fade_in_ticks: Some(value.round() as u64 * 1_000), fade_out_ticks: None,
                                }, session, busy, error, can_undo, can_redo),
                            }
                        }
                        label {
                            span { "Fade out" small { "{fade_out_ms as f64 / 1000.0:.1}s" } }
                            SettingsSlider { class: "editor-adjustment-slider", aria_label: "Fade out", min: 0.0, max: duration_ms.saturating_sub(fade_in_ms) as f64, step: 100.0, value: fade_out_ms as f64, disabled: false,
                                oninput: move |_value: f64| {},
                                oncommit: move |value: f64| submit_editor_edit(EditOperation::PatchAudioFades {
                                    clip_id: fade_out_clip_id.clone(), fade_in_ticks: None, fade_out_ticks: Some(value.round() as u64 * 1_000),
                                }, session, busy, error, can_undo, can_redo),
                            }
                        }
                    } }
                }
            }
        }
    }
}

fn seek_to_transcript_time(
    ticks: u64,
    mut playing: Signal<bool>,
    mut playhead_seconds: Signal<f64>,
) {
    let seconds = ticks as f64 / f64::from(kelios_project::TIMELINE_TICKS_PER_SECOND);
    playing.set(false);
    playhead_seconds.set(seconds);
    if let Some(media) = editor_preview_media() {
        let _ = media.pause();
    }
    seek_editor_media_to_timeline(seconds, false);
}

#[component]
fn TranscriptEditorPanel(
    transcript: Option<TranscriptTrack>,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
) -> Element {
    let mut selected_word = use_signal(String::new);
    let import_busy = use_signal(|| false);
    let mut caption_text = use_signal(String::new);
    let mut caption_start = use_signal(|| String::from("0.0"));
    let mut caption_end = use_signal(|| String::from("3.0"));
    let mut caption_error = use_signal(String::new);
    let has_transcript = transcript.is_some();
    let selected = transcript.as_ref().and_then(|transcript| {
        transcript
            .segments
            .iter()
            .find_map(|segment| segment.words.iter()
                .find(|word| word.id == selected_word())
                .map(|word| (transcript.id.clone(), word.clone(), segment.linked_media)))
    });
    rsx! {
        div { class: "editor-transcript-panel",
            automatic_captions::AutomaticCaptions {session,can_undo,can_redo}
            div { class: "editor-transcript-toolbar",
                div {
                    strong { "Timed transcript" }
                    small { "Corrections keep timing. Deletions remove linked media." }
                }
                button {
                    class: "app-primary-action editor-panel-primary-action",
                    disabled: import_busy(),
                    onclick: move |_| submit_editor_transcript_import(
                        session, import_busy, error, can_undo, can_redo,
                    ),
                    if transcript.is_some() { "Replace" } else { "Import SRT/VTT" }
                }
            }
            details { class: "editor-caption-create", open: !has_transcript,
                summary { "New caption" }
            div { class: "editor-manual-caption-form",
                label { "Caption text",
                    input {
                        r#type: "text",
                        maxlength: "1000",
                        value: "{caption_text}",
                        placeholder: "Write a caption…",
                        oninput: move |event| caption_text.set(event.value()),
                    }
                }
                div { class: "editor-manual-caption-timing",
                    label { "Start (s)",
                        input {
                            r#type: "number", min: "0", step: "0.1",
                            value: "{caption_start}",
                            oninput: move |event| caption_start.set(event.value()),
                        }
                    }
                    label { "End (s)",
                        input {
                            r#type: "number", min: "0", step: "0.1",
                            value: "{caption_end}",
                            oninput: move |event| caption_end.set(event.value()),
                        }
                    }
                }
                div { class: "editor-manual-caption-actions",
                    button {
                        title: "Start caption at playhead",
                        onclick: move |_| {
                            let duration = session.read().as_ref().map(|active| active.project.duration_seconds()).unwrap_or(0.0);
                            let start = playhead_seconds().clamp(0.0, duration);
                            caption_start.set(format!("{start:.1}"));
                            caption_end.set(format!("{:.1}", (start + 3.0).min(duration)));
                        },
                        "Use playhead"
                    }
                    button {
                        class: "app-primary-action",
                        disabled: false,
                        onclick: move |_| {
                            let start = caption_start().parse::<f64>().ok();
                            let end = caption_end().parse::<f64>().ok();
                            let text = caption_text();
                            let duration = session.read().as_ref().map(|active| active.project.duration_seconds()).unwrap_or(0.0);
                            match (start, end) {
                                (Some(start), Some(end)) if start.is_finite() && end.is_finite()
                                    && start >= 0.0 && end > start && end <= duration
                                    && !text.trim().is_empty() && text.len() <= 1_000 => {
                                        caption_error.set(String::new());
                                        submit_editor_edit(
                                            EditOperation::AddCaption {
                                                start_ticks: kelios_project::seconds_to_ticks(start),
                                                end_ticks: kelios_project::seconds_to_ticks(end),
                                                text,
                                            },
                                            session, busy, error, can_undo, can_redo,
                                        );
                                    }
                                _ => caption_error.set(String::from("Enter caption text and valid start/end times within the video.")),
                            }
                        },
                        "Add caption"
                    }
                }
                if !caption_error().is_empty() {
                    p { class: "editor-caption-form-error", "{caption_error}" }
                }
            }
            }
            if let Some(transcript) = transcript {
                div { class: "editor-caption-output-row",
                    span { "Show captions in video" }
                    button {
                        class: if session.read().as_ref().is_some_and(|active| active.project.captions_enabled) { "editor-caption-output-toggle enabled" } else { "editor-caption-output-toggle" },
                        aria_pressed: session.read().as_ref().is_some_and(|active| active.project.captions_enabled),
                        disabled: false,
                        onclick: move |_| {
                            let enabled = session.read().as_ref().is_some_and(|active| active.project.captions_enabled);
                            submit_editor_edit(
                                EditOperation::SetCaptionsEnabled { enabled: !enabled },
                                session, busy, error, can_undo, can_redo,
                            );
                        },
                        if session.read().as_ref().is_some_and(|active| active.project.captions_enabled) { "On" } else { "Off" }
                    }
                }
                div { class: "editor-caption-style-picker", aria_label: "Caption style",
                    for (style, label) in [
                        (kelios_project::CaptionStyle::Box, "Box"),
                        (kelios_project::CaptionStyle::Outline, "Outline"),
                        (kelios_project::CaptionStyle::Minimal, "Minimal"),
                    ] {
                        button {
                            class: if session.read().as_ref().is_some_and(|active| active.project.caption_style == style) { "selected" } else { "" },
                            aria_pressed: session.read().as_ref().is_some_and(|active| active.project.caption_style == style),
                            disabled: false,
                            onclick: move |_| submit_editor_edit(
                                EditOperation::SetCaptionStyle { style },
                                session, busy, error, can_undo, can_redo,
                            ),
                            "{label}"
                        }
                    }
                }
                div { class: "editor-transcript-list",
                    for segment in transcript.segments.iter() {
                        {
                            let transcript_id = transcript.id.clone();
                            let delete_transcript_id = transcript_id.clone();
                            let segment_id = segment.id.clone();
                            let delete_segment_id = segment_id.clone();
                            let segment_text = segment.text();
                            let sentence_word_ids = segment
                                .words
                                .iter()
                                .map(|word| word.id.clone())
                                .collect::<Vec<_>>();
                            let segment_start = segment.start_ticks;
                            let linked_media = segment.linked_media;
                            rsx! {
                                article { class: "editor-transcript-segment", key: "{segment.id}",
                                    div { class: "editor-transcript-segment-heading",
                                        button {
                                            class: "editor-transcript-time",
                                            title: "Seek to sentence",
                                            onclick: move |_| seek_to_transcript_time(
                                                segment_start, playing, playhead_seconds,
                                            ),
                                            {fmt_timeline_time(
                                                segment_start as f64
                                                    / f64::from(kelios_project::TIMELINE_TICKS_PER_SECOND),
                                                true,
                                            )}
                                        }
                                        button {
                                            class: "editor-transcript-delete-sentence",
                                            title: if linked_media { "Remove sentence and linked media" } else { "Remove caption" },
                                            aria_label: if linked_media { "Remove sentence and linked media" } else { "Remove caption" },
                                            disabled: false,
                                            onclick: move |_| submit_editor_edit(
                                                if linked_media { EditOperation::DeleteTranscriptWords {
                                                    transcript_id: delete_transcript_id.clone(),
                                                    word_ids: sentence_word_ids.clone(),
                                                }} else { EditOperation::RemoveCaption { segment_id: delete_segment_id.clone() } },
                                                session, busy, error, can_undo, can_redo,
                                            ),
                                            Trash { size: 14, stroke_width: 2 }
                                        }
                                    }
                                    input {
                                        class: "editor-transcript-sentence",
                                        aria_label: "Transcript sentence",
                                        value: "{segment_text}",
                                        disabled: false,
                                        onchange: move |event| {
                                            let next = event.value();
                                            if next.split_whitespace().collect::<Vec<_>>().join(" ")
                                                != segment_text
                                            {
                                                submit_editor_edit(
                                                    EditOperation::SetTranscriptSegmentText {
                                                        transcript_id: transcript_id.clone(),
                                                        segment_id: segment_id.clone(),
                                                        text: next,
                                                    },
                                                    session, busy, error, can_undo, can_redo,
                                                );
                                            }
                                        }
                                    }
                                    div { class: "editor-transcript-words", aria_label: "Timed words",
                                        for word in segment.words.iter() {
                                            {
                                                let word_id = word.id.clone();
                                                let word_start = word.start_ticks;
                                                rsx! {
                                                    button {
                                                        class: if selected_word() == word.id { "editor-transcript-word selected" } else { "editor-transcript-word" },
                                                        key: "{word.id}",
                                                        title: "Select timed word",
                                                        aria_pressed: selected_word() == word.id,
                                                        onclick: move |_| {
                                                            selected_word.set(word_id.clone());
                                                            seek_to_transcript_time(
                                                                word_start, playing, playhead_seconds,
                                                            );
                                                        },
                                                        "{word.text}"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some((transcript_id, word, linked_media)) = selected {
                    div { class: "editor-transcript-selection",
                        div {
                            input {
                                aria_label: "Selected transcript word",
                                value: "{word.text}",
                                disabled: false,
                                onchange: {
                                    let transcript_id = transcript_id.clone();
                                    let word_id = word.id.clone();
                                    let original = word.text.clone();
                                    move |event| {
                                        let next = event.value();
                                        if next.trim() != original {
                                            submit_editor_edit(
                                                EditOperation::SetTranscriptWordText {
                                                    transcript_id: transcript_id.clone(),
                                                    word_id: word_id.clone(),
                                                    text: next,
                                                },
                                                session, busy, error, can_undo, can_redo,
                                            );
                                        }
                                    }
                                }
                            }
                            small {
                                {format!(
                                    "{}–{}",
                                    fmt_timeline_time(
                                        word.start_ticks as f64
                                            / f64::from(kelios_project::TIMELINE_TICKS_PER_SECOND),
                                        true,
                                    ),
                                    fmt_timeline_time(
                                        word.end_ticks as f64
                                            / f64::from(kelios_project::TIMELINE_TICKS_PER_SECOND),
                                        true,
                                    ),
                                )}
                            }
                        }
                        button {
                            disabled: false,
                            onclick: move |_| {
                                selected_word.set(String::new());
                                submit_editor_edit(
                                    EditOperation::DeleteTranscriptWords {
                                        transcript_id: transcript_id.clone(),
                                        word_ids: vec![word.id.clone()],
                                    },
                                    session, busy, error, can_undo, can_redo,
                                );
                            },
                            Trash { size: 14, stroke_width: 2 }
                            span { if linked_media { "Remove from video" } else { "Remove word" } }
                        }
                    }
                }
            } else {
                p { class: "editor-panel-hint", "Manual captions appear in the preview and export." }
            }
        }
    }
}
