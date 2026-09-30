use super::*;

const EDITOR_TOOL_TABS: [(&str, &str); 5] = [
    ("media", "Media"),
    ("captions", "Captions"),
    ("audio", "Audio"),
    ("elements", "Elements"),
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
        "history" => rsx! { Clock3 { size: 18, stroke_width: 2 } },
        _ => rsx! { Clapperboard { size: 18, stroke_width: 2 } },
    }
}

fn tool_description(tool: &str) -> &'static str {
    match tool {
        "captions" => "Generate, review, and style captions for this project.",
        "audio" => "Add music, sound effects, and additional audio tracks.",
        "elements" => "Add shapes, stickers, images, and visual overlays.",
        _ => "Imported video, images, and recordings will appear here.",
    }
}

#[component]
pub(super) fn EditorToolsPanel(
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
    let mut active_tool = use_signal(|| String::from("media"));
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
            nav { class: "editor-tools-tabs", aria_label: "Editor tools",
                for (value, label) in EDITOR_TOOL_TABS {
                    button {
                        class: if active_tool() == value { "active" } else { "" },
                        aria_pressed: active_tool() == value,
                        title: "{label}",
                        onclick: move |_| active_tool.set(String::from(value)),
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
                    disabled: busy(),
                    onclick: move |_| submit_editor_asset_import("elements", session, busy, error, can_undo, can_redo),
                    Plus { size: 15, stroke_width: 2 }
                    "Import image"
                }
            }
            p { class: "editor-library-section-label", "Shapes & stickers" }
            div { class: "editor-element-presets",
                for (kind, label) in [("rectangle", "Rectangle"), ("circle", "Circle"), ("arrow", "Arrow"), ("star", "Star"), ("callout", "Callout")] {
                    button {
                        disabled: busy(),
                        onclick: move |_| submit_editor_element_create(String::from(kind), playhead_ticks(), session, busy, error, can_undo, can_redo),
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
                                disabled: busy(),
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
                ElementControls { clip, session, busy, error, can_undo, can_redo }
            } else {
                p { class: "editor-panel-hint", "Select an element on the timeline to position or animate it." }
            }
        }
    }
}

#[component]
fn ElementControls(
    clip: TimelineClip,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
) -> Element {
    let visual = clip.visual;
    let clip_duration = clip.duration_ticks;
    rsx! { section { class: "editor-element-controls",
        h3 { "Selected element" }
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
                input { r#type: "range", min: "{min}", max: "{max}", step: "{step}", value: "{value}",
                    onchange: move |event| if let Ok(value) = event.value().parse::<i32>() {
                        let mut next = visual;
                        match property {
                            "x" => next.position_x_milli = value,
                            "y" => next.position_y_milli = value,
                            "scale" => next.scale_milli = value as u16,
                            "rotation" => next.rotation_milli_degrees = value * 1000,
                            _ => next.opacity_milli = value as u16,
                        }
                        submit_element_visual_edit(clip_id.clone(), clip_duration, next, EditorElementSignals { session, busy, error, can_undo, can_redo });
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
                    rsx! { button { class: if visual.entrance_animation == animation { "active" } else { "" }, onclick: move |_| { let mut next = visual; next.entrance_animation = animation; submit_element_visual_edit(clip_id.clone(), clip_duration, next, EditorElementSignals { session, busy, error, can_undo, can_redo }); }, "{label}" } }
                }
            }
        }
        p { class: "editor-library-section-label", "Exit" }
        div { class: "editor-choice-grid",
            for (animation, label) in [(ElementAnimation::None, "None"), (ElementAnimation::Fade, "Fade"), (ElementAnimation::Scale, "Scale"), (ElementAnimation::SlideUp, "Slide up")] {
                {
                    let clip_id = clip.id.clone();
                    rsx! { button { class: if visual.exit_animation == animation { "active" } else { "" }, onclick: move |_| { let mut next = visual; next.exit_animation = animation; submit_element_visual_edit(clip_id.clone(), clip_duration, next, EditorElementSignals { session, busy, error, can_undo, can_redo }); }, "{label}" } }
                }
            }
        }
        label {
            span { "Animation duration" small { "{visual.animation_duration_ticks / 1000}ms" } }
            input { r#type: "range", min: "100", max: "1000", step: "50", value: "{visual.animation_duration_ticks / 1000}", onchange: { let clip_id = clip.id.clone(); move |event| if let Ok(value) = event.value().parse::<u64>() { let mut next = visual; next.animation_duration_ticks = value * 1000; submit_element_visual_edit(clip_id.clone(), clip_duration, next, EditorElementSignals { session, busy, error, can_undo, can_redo }); } } }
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
    next: kelios_project::VisualAdjustment,
    signals: EditorElementSignals,
) {
    let EditorElementSignals { session, busy, error, can_undo, can_redo } = signals;
    submit_editor_edit(
        EditOperation::SetElementVisual {
            clip_id,
            position_x_milli: next.position_x_milli,
            position_y_milli: next.position_y_milli,
            scale_milli: next.scale_milli,
            opacity_milli: next.opacity_milli,
            rotation_milli_degrees: next.rotation_milli_degrees,
            entrance_animation: next.entrance_animation,
            exit_animation: next.exit_animation,
            animation_duration_ticks: next.animation_duration_ticks.min(clip_duration),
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
                    && active.project.assets.iter().any(|asset| {
                        asset.id == clip.asset_id && asset.kind == AssetKind::Audio
                    })
            })
            .cloned()
    });
    rsx! {
        div { class: "editor-asset-library",
            button {
                class: "app-primary-action editor-panel-primary-action",
                disabled: busy(),
                onclick: move |_| submit_editor_asset_import(
                    if audio { "audio" } else { "media" },
                    session,
                    busy,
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
                                    disabled: busy(),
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
                            input {
                                r#type: "range", min: "0", max: "2000", step: "10", value: "{gain}",
                                oninput: move |event| if let Ok(value) = event.value().parse::<u16>() {
                                    submit_editor_edit(EditOperation::SetAudio {
                                        clip_id: clip_id.clone(), gain_milli: value, muted: false,
                                    }, session, busy, error, can_undo, can_redo);
                                }
                            }
                        }
                        label {
                            span { "Fade in" small { "{fade_in_ms as f64 / 1000.0:.1}s" } }
                            input {
                                r#type: "range", min: "0", max: "{duration_ms.saturating_sub(fade_out_ms)}", step: "100", value: "{fade_in_ms}",
                                oninput: move |event| if let Ok(value) = event.value().parse::<u64>() {
                                    submit_editor_edit(EditOperation::SetAudioFades {
                                        clip_id: fade_in_clip_id.clone(), fade_in_ticks: value * 1_000, fade_out_ticks: fade_out_ms * 1_000,
                                    }, session, busy, error, can_undo, can_redo);
                                }
                            }
                        }
                        label {
                            span { "Fade out" small { "{fade_out_ms as f64 / 1000.0:.1}s" } }
                            input {
                                r#type: "range", min: "0", max: "{duration_ms.saturating_sub(fade_in_ms)}", step: "100", value: "{fade_out_ms}",
                                oninput: move |event| if let Ok(value) = event.value().parse::<u64>() {
                                    submit_editor_edit(EditOperation::SetAudioFades {
                                        clip_id: fade_out_clip_id.clone(), fade_in_ticks: fade_in_ms * 1_000, fade_out_ticks: value * 1_000,
                                    }, session, busy, error, can_undo, can_redo);
                                }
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
    let selected = transcript.as_ref().and_then(|transcript| {
        transcript
            .segments
            .iter()
            .flat_map(|segment| segment.words.iter())
            .find(|word| word.id == selected_word())
            .map(|word| (transcript.id.clone(), word.clone()))
    });
    rsx! {
        div { class: "editor-transcript-panel",
            div { class: "editor-transcript-toolbar",
                div {
                    strong { "Timed transcript" }
                    small { "Corrections keep timing. Deletions remove linked media." }
                }
                button {
                    class: "app-primary-action editor-panel-primary-action",
                    disabled: busy(),
                    onclick: move |_| submit_editor_transcript_import(
                        session, busy, error, can_undo, can_redo,
                    ),
                    if transcript.is_some() { "Replace" } else { "Import SRT/VTT" }
                }
            }
            if let Some(transcript) = transcript {
                div { class: "editor-transcript-list",
                    for segment in transcript.segments.iter() {
                        {
                            let transcript_id = transcript.id.clone();
                            let delete_transcript_id = transcript_id.clone();
                            let segment_id = segment.id.clone();
                            let segment_text = segment.text();
                            let sentence_word_ids = segment
                                .words
                                .iter()
                                .map(|word| word.id.clone())
                                .collect::<Vec<_>>();
                            let segment_start = segment.start_ticks;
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
                                            title: "Remove sentence and linked media",
                                            aria_label: "Remove sentence and linked media",
                                            disabled: busy(),
                                            onclick: move |_| submit_editor_edit(
                                                EditOperation::DeleteTranscriptWords {
                                                    transcript_id: delete_transcript_id.clone(),
                                                    word_ids: sentence_word_ids.clone(),
                                                },
                                                session, busy, error, can_undo, can_redo,
                                            ),
                                            Trash { size: 14, stroke_width: 2 }
                                        }
                                    }
                                    input {
                                        class: "editor-transcript-sentence",
                                        aria_label: "Transcript sentence",
                                        value: "{segment_text}",
                                        disabled: busy(),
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
                if let Some((transcript_id, word)) = selected {
                    div { class: "editor-transcript-selection",
                        div {
                            input {
                                aria_label: "Selected transcript word",
                                value: "{word.text}",
                                disabled: busy(),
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
                            disabled: busy(),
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
                            span { "Remove from video" }
                        }
                    }
                }
            } else {
                div { class: "editor-tools-empty editor-transcript-empty",
                    Captions { size: 24, stroke_width: 2 }
                    strong { "No timed transcript" }
                    p { "Import an SRT or VTT file to edit words and sentences against the recording." }
                }
            }
        }
    }
}
