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
static OVERLAYS_CSS: Asset = asset!(
    "/assets/overlays.css",
    AssetOptions::css().with_static_head(true)
);

/// Installs every style layer in a stable cascade order for both the main
/// workspace and auxiliary Tauri windows.
#[component]
pub(super) fn Stylesheets() -> Element {
    rsx! {
        link { rel: "stylesheet", href: BASE_CSS }
        link { rel: "stylesheet", href: RECORDER_CSS }
        link { rel: "stylesheet", href: EDITOR_CSS }
        link { rel: "stylesheet", href: OVERLAYS_CSS }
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

pub(super) async fn set_cursor_suppressed(suppressed: bool) {
    #[derive(Serialize)]
    struct Args {
        suppressed: bool,
    }
    if let Ok(args) = serde_wasm_bindgen::to_value(&Args { suppressed }) {
        let _ = invoke("set_recording_cursor_suppressed", args).await;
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
