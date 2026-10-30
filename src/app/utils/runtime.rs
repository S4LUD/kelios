use super::*;
use wasm_bindgen_futures::JsFuture;

/// Stylesheet emitted into the document head before the WebView paints.
static BASE_CSS: Asset = asset!(
    "/assets/styles.css",
    AssetOptions::css().with_static_head(true)
);
static RECORDER_CSS: Asset = asset!(
    "/assets/recorder.css",
    AssetOptions::css().with_static_head(true)
);
// Preserve recorder rule order before editor styles in both startup paths.
static RECORDER_SHELL_CSS: Asset = asset!(
    "/assets/recorder/00-shell.css",
    AssetOptions::css().with_static_head(true)
);
static RECORDER_HOME_CSS: Asset = asset!(
    "/assets/recorder/01-home.css",
    AssetOptions::css().with_static_head(true)
);
static RECORDER_WORKSPACE_CSS: Asset = asset!(
    "/assets/recorder/02-workspace.css",
    AssetOptions::css().with_static_head(true)
);
static RECORDER_SETTINGS_CSS: Asset = asset!(
    "/assets/recorder/03-settings.css",
    AssetOptions::css().with_static_head(true)
);
static RECORDER_SOURCE_PICKER_CSS: Asset = asset!(
    "/assets/recorder/04-source-picker.css",
    AssetOptions::css().with_static_head(true)
);
static RECORDER_THEME_CSS: Asset = asset!(
    "/assets/recorder/05-theme.css",
    AssetOptions::css().with_static_head(true)
);
static RECORDER_SHARED_DIALOGS_CSS: Asset = asset!(
    "/assets/recorder/06-shared-dialogs.css",
    AssetOptions::css().with_static_head(true)
);
static RECORDER_SETTINGS_UTILITIES_CSS: Asset = asset!(
    "/assets/recorder/07-settings-utilities.css",
    AssetOptions::css().with_static_head(true)
);
static EDITOR_CSS: Asset = asset!(
    "/assets/editor.css",
    AssetOptions::css().with_static_head(true)
);
// Keep editor modules in their original cascade order, before project styles.
static EDITOR_SHELL_CSS: Asset = asset!(
    "/assets/editor/00-shell.css",
    AssetOptions::css().with_static_head(true)
);
static EDITOR_EFFECTS_CSS: Asset = asset!(
    "/assets/editor/01-effects.css",
    AssetOptions::css().with_static_head(true)
);
static EDITOR_NAVIGATION_CSS: Asset = asset!(
    "/assets/editor/02-navigation.css",
    AssetOptions::css().with_static_head(true)
);
static EDITOR_WORKSPACE_CSS: Asset = asset!(
    "/assets/editor/03-workspace.css",
    AssetOptions::css().with_static_head(true)
);
static EDITOR_PANELS_CSS: Asset = asset!(
    "/assets/editor/04-panels.css",
    AssetOptions::css().with_static_head(true)
);
static EDITOR_AI_CSS: Asset = asset!(
    "/assets/editor/05-ai.css",
    AssetOptions::css().with_static_head(true)
);
static EDITOR_PREVIEW_CSS: Asset = asset!(
    "/assets/editor/06-preview.css",
    AssetOptions::css().with_static_head(true)
);
static EDITOR_TIMELINE_CSS: Asset = asset!(
    "/assets/editor/07-timeline.css",
    AssetOptions::css().with_static_head(true)
);
static EDITOR_DRAWER_CSS: Asset = asset!(
    "/assets/editor/08-drawer.css",
    AssetOptions::css().with_static_head(true)
);
static EDITOR_CREATOR_CSS: Asset = asset!(
    "/assets/editor/09-creator.css",
    AssetOptions::css().with_static_head(true)
);
static EDITOR_DOCK_CSS: Asset = asset!(
    "/assets/editor/10-dock.css",
    AssetOptions::css().with_static_head(true)
);
static PROJECT_PICKER_CSS: Asset = asset!(
    "/assets/project_picker.css",
    AssetOptions::css().with_static_head(true)
);
static OVERLAYS_CSS: Asset = asset!(
    "/assets/overlays.css",
    AssetOptions::css().with_static_head(true)
);
// Preserve overlay rule order in runtime links and the path-sorted static head.
static OVERLAYS_CAPTURE_SELECTION_CSS: Asset = asset!(
    "/assets/overlays/00-capture-selection.css",
    AssetOptions::css().with_static_head(true)
);
static OVERLAYS_COUNTDOWN_CSS: Asset = asset!(
    "/assets/overlays/01-countdown.css",
    AssetOptions::css().with_static_head(true)
);
static OVERLAYS_FLOATING_CONTROLS_CSS: Asset = asset!(
    "/assets/overlays/02-floating-controls.css",
    AssetOptions::css().with_static_head(true)
);
static OVERLAYS_ANNOTATIONS_CSS: Asset = asset!(
    "/assets/overlays/03-annotations.css",
    AssetOptions::css().with_static_head(true)
);
static OVERLAYS_NOTIFICATIONS_CSS: Asset = asset!(
    "/assets/overlays/04-notifications.css",
    AssetOptions::css().with_static_head(true)
);
static OVERLAYS_CAMERA_CSS: Asset = asset!(
    "/assets/overlays/05-camera.css",
    AssetOptions::css().with_static_head(true)
);
static OVERLAYS_RESPONSIVE_CSS: Asset = asset!(
    "/assets/overlays/06-responsive.css",
    AssetOptions::css().with_static_head(true)
);
static TELEPROMPTER_CSS: Asset = asset!(
    "/assets/teleprompter.css",
    AssetOptions::css().with_static_head(true)
);
static NOTES_CSS: Asset = asset!(
    "/assets/invisible_notes.css",
    AssetOptions::css().with_static_head(true)
);
static LIVE_TRANSCRIPT_CSS:Asset=asset!("/assets/live_transcript.css",AssetOptions::css().with_static_head(true));
static DROPDOWNS_CSS: Asset = asset!(
    "/assets/dropdowns.css",
    AssetOptions::css().with_static_head(true)
);

/// Installs every style layer in a stable cascade order for both the main
/// workspace and auxiliary Tauri windows.
#[component]
pub(super) fn Stylesheets() -> Element {
    use_hook(install_dark_theme);
    let mut dropdown_positioner=use_signal(||None::<document::Eval>);
    use_effect(move || {
        if dropdown_positioner.peek().is_none() {
            dropdown_positioner.set(Some(document::eval(include_str!("../../../assets/dropdown-positioning.js"))));
        }
    });
    use_drop(move || {if let Some(evaluator)=*dropdown_positioner.peek(){let _=evaluator.send(serde_json::json!({"stop":true}));}});
    rsx! {
        link { rel: "stylesheet", href: BASE_CSS }
        link { rel: "stylesheet", href: RECORDER_CSS }
        link { rel: "stylesheet", href: RECORDER_SHELL_CSS }
        link { rel: "stylesheet", href: RECORDER_HOME_CSS }
        link { rel: "stylesheet", href: RECORDER_WORKSPACE_CSS }
        link { rel: "stylesheet", href: RECORDER_SETTINGS_CSS }
        link { rel: "stylesheet", href: RECORDER_SOURCE_PICKER_CSS }
        link { rel: "stylesheet", href: RECORDER_THEME_CSS }
        link { rel: "stylesheet", href: RECORDER_SHARED_DIALOGS_CSS }
        link { rel: "stylesheet", href: RECORDER_SETTINGS_UTILITIES_CSS }
        link { rel: "stylesheet", href: EDITOR_CSS }
        link { rel: "stylesheet", href: EDITOR_SHELL_CSS }
        link { rel: "stylesheet", href: EDITOR_EFFECTS_CSS }
        link { rel: "stylesheet", href: EDITOR_NAVIGATION_CSS }
        link { rel: "stylesheet", href: EDITOR_WORKSPACE_CSS }
        link { rel: "stylesheet", href: EDITOR_PANELS_CSS }
        link { rel: "stylesheet", href: EDITOR_AI_CSS }
        link { rel: "stylesheet", href: EDITOR_PREVIEW_CSS }
        link { rel: "stylesheet", href: EDITOR_TIMELINE_CSS }
        link { rel: "stylesheet", href: EDITOR_DRAWER_CSS }
        link { rel: "stylesheet", href: EDITOR_CREATOR_CSS }
        link { rel: "stylesheet", href: EDITOR_DOCK_CSS }
        link { rel: "stylesheet", href: PROJECT_PICKER_CSS }
        link { rel: "stylesheet", href: OVERLAYS_CSS }
        link { rel: "stylesheet", href: OVERLAYS_CAPTURE_SELECTION_CSS }
        link { rel: "stylesheet", href: OVERLAYS_COUNTDOWN_CSS }
        link { rel: "stylesheet", href: OVERLAYS_FLOATING_CONTROLS_CSS }
        link { rel: "stylesheet", href: OVERLAYS_ANNOTATIONS_CSS }
        link { rel: "stylesheet", href: OVERLAYS_NOTIFICATIONS_CSS }
        link { rel: "stylesheet", href: OVERLAYS_CAMERA_CSS }
        link { rel: "stylesheet", href: OVERLAYS_RESPONSIVE_CSS }
        link { rel: "stylesheet", href: TELEPROMPTER_CSS }
        link { rel: "stylesheet", href: NOTES_CSS }
        link { rel: "stylesheet", href: LIVE_TRANSCRIPT_CSS }
        link { rel: "stylesheet", href: DROPDOWNS_CSS }
    }
}

// Run before workspace DOM is committed, including auxiliary windows. Legacy
// appearance preferences and the OS color scheme no longer control the app.
fn install_dark_theme() {
    let Some(window) = web_sys::window() else {
        return;
    };
    if let Some(root) = window
        .document()
        .and_then(|document| document.document_element())
    {
        let _ = root.set_attribute("data-theme", "dark");
        let _ = root.remove_attribute("data-theme-preference");
    }
    if let Ok(Some(storage)) = window.local_storage() {
        let _ = storage.remove_item("kelios-theme");
    }
}

/// wasm-compatible sleep.
pub(super) async fn sleep_ms(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        if let Some(window) = web_sys::window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
        }
    });
    let _ = JsFuture::from(promise).await;
}

pub(super) fn prefers_reduced_motion() -> bool {
    web_sys::window()
        .and_then(|window| {
            window
                .match_media("(prefers-reduced-motion: reduce)")
                .ok()
                .flatten()
        })
        .is_some_and(|query| query.matches())
}

pub(super) async fn set_cursor_suppressed(suppressed: bool) {
    #[derive(Serialize)]
    struct Args {
        suppressed: bool,
    }
    if let Ok(args) = serde_wasm_bindgen::to_value(&Args { suppressed }) {
        let _ = invoke("set_recording_cursor_suppressed", args).await;
    }
}

pub(super) async fn ack_command(command: &str, args: JsValue) -> Result<(), String> {
    match serde_wasm_bindgen::from_value::<Ack>(invoke(command, args).await) {
        Ok(response) if response.ok => Ok(()),
        Ok(response) => Err(response.error.unwrap_or_else(|| String::from("Command failed."))),
        Err(_) => Err(String::from("Unexpected command response.")),
    }
}

/// Resolves on the browser's next paint so visual playback indicators can
/// track media without forcing the complete Dioxus editor tree to re-render.
pub(super) async fn next_animation_frame() {
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        if let Some(window) = web_sys::window() {
            let _ = window.request_animation_frame(&resolve);
        } else {
            let _ = resolve.call0(&JsValue::NULL);
        }
    });
    let _ = JsFuture::from(promise).await;
}

/// Reveals the native main window only after Dioxus has committed and the
/// WebView has had an opportunity to paint. The separate static splash window
/// remains visible during WASM startup, so users never see an empty main view.
pub(super) async fn complete_startup() {
    let Some(window) = web_sys::window() else {
        return;
    };
    if window.location().hash().is_ok_and(|hash| !hash.is_empty()) {
        return;
    }

    next_animation_frame().await;
    next_animation_frame().await;
    let _ = invoke("complete_startup", JsValue::UNDEFINED).await;
}
