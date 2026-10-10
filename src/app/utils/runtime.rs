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
static EDITOR_CSS: Asset = asset!(
    "/assets/editor.css",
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
static TELEPROMPTER_CSS: Asset = asset!(
    "/assets/teleprompter.css",
    AssetOptions::css().with_static_head(true)
);
static NOTES_CSS: Asset = asset!(
    "/assets/invisible_notes.css",
    AssetOptions::css().with_static_head(true)
);
static DROPDOWNS_CSS: Asset = asset!(
    "/assets/dropdowns.css",
    AssetOptions::css().with_static_head(true)
);

/// Installs every style layer in a stable cascade order for both the main
/// workspace and auxiliary Tauri windows.
#[component]
pub(super) fn Stylesheets() -> Element {
    use_hook(install_theme_runtime);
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
        link { rel: "stylesheet", href: EDITOR_CSS }
        link { rel: "stylesheet", href: PROJECT_PICKER_CSS }
        link { rel: "stylesheet", href: OVERLAYS_CSS }
        link { rel: "stylesheet", href: TELEPROMPTER_CSS }
        link { rel: "stylesheet", href: NOTES_CSS }
        link { rel: "stylesheet", href: DROPDOWNS_CSS }
    }
}

const THEME_STORAGE_KEY: &str = "kelios-theme";

pub(super) fn stored_theme_preference_override() -> Option<String> {
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item(THEME_STORAGE_KEY).ok().flatten())
        .filter(|theme| matches!(theme.as_str(), "system" | "light" | "dark"))
}

pub(super) fn stored_theme_preference() -> String {
    stored_theme_preference_override().unwrap_or_else(|| String::from("system"))
}

pub(super) fn apply_theme_preference(preference: &str, persist: bool) {
    let preference = match preference {
        "light" | "dark" => preference,
        _ => "system",
    };
    let Some(window) = web_sys::window() else {
        return;
    };
    let dark = preference == "dark"
        || (preference == "system"
            && window
                .match_media("(prefers-color-scheme: dark)")
                .ok()
                .flatten()
                .is_some_and(|query| query.matches()));
    if let Some(root) = window
        .document()
        .and_then(|document| document.document_element())
    {
        let _ = root.set_attribute("data-theme", if dark { "dark" } else { "light" });
        let _ = root.set_attribute("data-theme-preference", preference);
    }
    if persist
        && let Ok(Some(storage)) = window.local_storage()
    {
        let _ = storage.set_item(THEME_STORAGE_KEY, preference);
    }
}

fn install_theme_runtime() {
    apply_theme_preference(&stored_theme_preference(), false);
    let Some(window) = web_sys::window() else {
        return;
    };

    let storage_listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        apply_theme_preference(&stored_theme_preference(), false);
    });
    let _ = window
        .add_event_listener_with_callback("storage", storage_listener.as_ref().unchecked_ref());
    storage_listener.forget();

    let Some(query) = window
        .match_media("(prefers-color-scheme: dark)")
        .ok()
        .flatten()
    else {
        return;
    };
    let system_listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        if stored_theme_preference() == "system" {
            apply_theme_preference("system", false);
        }
    });
    let _ =
        query.add_event_listener_with_callback("change", system_listener.as_ref().unchecked_ref());
    system_listener.forget();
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
