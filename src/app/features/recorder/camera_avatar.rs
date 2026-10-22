use super::*;
#[derive(Clone, Deserialize, PartialEq, Default)]
struct AvatarJob {
    state: String,
    completed: u64,
    total: u64,
    elapsed_seconds: u64,
    error: Option<String>,
}
impl AvatarJob {
    fn active(&self) -> bool {
        matches!(
            self.state.as_str(),
            "preparing" | "downloading" | "retrying" | "extracting" | "verifying" | "finishing"
        )
    }
}
#[derive(Clone, Deserialize, PartialEq, Default)]
struct AvatarState {
    supported: bool,
    installed: bool,
    enabled: bool,
    custom_art: bool,
    #[serde(default)] vrm: bool,
    #[serde(default)] model_name: Option<String>,
    #[serde(default)] calibrated: bool,
    tracking: bool,
    error: Option<String>,
    job: Option<AvatarJob>,
}
#[derive(Deserialize)]
struct AvatarReply {
    ok: bool,
    data: Option<AvatarState>,
    error: Option<String>,
}
#[component]
pub(super) fn CameraAvatarControls(#[props(default)] settings:bool) -> Element {
    let mut state = use_signal(AvatarState::default);
    let mut loaded = use_signal(|| false);
    let busy = use_signal(|| false);
    let mut error = use_signal(String::new);
    let mut character_action=use_signal(||"current".to_owned());
    use_future(move || async move {
        loop {
            let result = serde_wasm_bindgen::from_value::<AvatarReply>(
                invoke("get_camera_avatar_state", JsValue::UNDEFINED).await,
            );
            match result {
                Ok(reply) if reply.ok => {
                    if let Some(next) = reply.data {
                        if next != *state.peek() {
                            state.set(next);
                        }
                        loaded.set(true);
                    }
                }
                Ok(reply) => error.set(
                    reply
                        .error
                        .unwrap_or_else(|| "Avatar status unavailable.".into()),
                ),
                Err(_) => error.set("Avatar status unavailable.".into()),
            }
            sleep_ms(500).await;
        }
    });
    let current = state();
    let model_name=current.model_name.clone().unwrap_or_else(||"VRM 1.0 avatar".into());
    let job = current.job.clone().unwrap_or_default();
    let installing = job.active();
    let percent = job
        .completed
        .saturating_mul(100)
        .checked_div(job.total)
        .unwrap_or(0)
        .min(100);
    let phase = match job.state.as_str() {
        "downloading" => "Downloading tracker",
        "retrying" => "Retrying connection",
        "extracting" => "Extracting tracker",
        "verifying" => "Verifying tracker",
        _ => "Preparing tracker",
    };
    let elapsed = format!(
        "{}:{:02}",
        job.elapsed_seconds / 60,
        job.elapsed_seconds % 60
    );
    rsx! {
        div {class:"camera-avatar-controls",
            div {class:if settings {"panel-heading camera-avatar-heading"}else{"camera-avatar-heading"},strong {if settings {"Camera avatar"}else{"Avatar"}}
                InfoHint {label:"Camera avatar",text:"Follows your face in the preview and new camera recordings. Your webcam must be on. Frames stay on your device.\n\nVRM avatars support head movement, zoom and vertical framing. Image avatars follow blinking and mouth movement only. Camera backgrounds, filters and mirror do not change the avatar. If tracking stops, an idle avatar stays visible instead of your camera image."}
            }
            div {class:"camera-avatar-body",
            if busy(){p {role:"status",span {class:"camera-avatar-spinner",aria_hidden:"true"} " Updating avatar…"}}
            if !loaded() {p {role:"status","Checking avatar tracker…"}}
            else if !current.supported {p {"Avatar tracking is currently available on Windows x64. macOS support is not included yet."}}
            else {
                div {class:"camera-mirror-row",
                    span {"Use avatar"}
                    button {r#type:"button",class:if current.enabled {"camera-mirror-switch on"}else{"camera-mirror-switch"},role:"switch",aria_checked:current.enabled,aria_label:"Use avatar instead of camera",disabled:busy()||installing||(!current.installed&&!current.enabled),onclick:move |_|avatar_command("set_camera_avatar",serde_json::json!({"enabled":!current.enabled}),busy,error),span {}}
                }
                if installing {
                    div {class:"camera-avatar-progress",role:"status",aria_live:"polite",
                        span {class:"camera-avatar-spinner",aria_hidden:"true"}
                        span {"{phase} · {elapsed} elapsed"}
                        if job.total>0 && matches!(job.state.as_str(),"downloading"|"extracting") {progress {value:percent,max:100,aria_label:"Avatar tracker installation progress"} span {"{percent}%"}}
                        button {r#type:"button",disabled:busy(),onclick:move |_|avatar_command("cancel_camera_avatar_download",serde_json::json!({}),busy,error),"Cancel installation"}
                    }
                } else {
                    if !current.installed {
                        p {"Tracker: 121 MB download · 209 MB installed"}
                    }
                    if !current.installed {button {r#type:"button",disabled:busy(),onclick:move |_|avatar_command("begin_camera_avatar_download",serde_json::json!({}),busy,error),"Download tracker"}}
                }
                if current.installed {
                    if current.enabled {div {class:"avatar-tracking-row",
                        p {class:"camera-avatar-status",role:"status",if !current.tracking {"Waiting for your face…"}else if current.vrm&&!current.calibrated {"Face forward to center…"}else{"Tracking your face"}}
                        if current.vrm {button {class:"avatar-recenter",r#type:"button",disabled:busy()||!current.tracking,onclick:move |_|avatar_command("recenter_camera_avatar",serde_json::json!({}),busy,error),"Recenter"}}
                    }}
                    div {class:"camera-avatar-art",
                      div {class:"camera-avatar-art-heading",span {"Character"}
                        InfoHint {label:"Avatar requirements",text:"3D: export VRM 1.0 from VRoid Studio (64 MB maximum). Requires head, blink and aa mouth expressions. Model stays on your device; import only characters you may use. Head movement, blinking and mouth opening follow your webcam. Advanced MToon effects and hair physics are not included.\n\nImages: choose a folder containing idle.png, blink.png, talk.png, and talk-blink.png. All four PNGs must have identical dimensions, up to 2048 × 2048 and 8 MB each. Transparency is supported."}
                      }
                      SettingsSelect {aria_label:"Avatar character",selected:character_action,disabled:busy()||installing,
                        options:vec![("current".into(),if current.vrm{model_name}else if current.custom_art{"Custom images".into()}else{"Built-in avatar".into()}),("vrm".into(),"Import VRM 1.0…".into()),("images".into(),"Import images…".into()),("builtin".into(),"Use built-in avatar".into())],
                        on_change:move|choice:String|{character_action.set("current".into());match choice.as_str(){"vrm"=>avatar_command("choose_camera_avatar_vrm",serde_json::json!({}),busy,error),"images"=>avatar_command("choose_camera_avatar_art",serde_json::json!({"builtin":false}),busy,error),"builtin"=>avatar_command("choose_camera_avatar_art",serde_json::json!({"builtin":true}),busy,error),_=>{}}}
                      }
                    }
                    if current.vrm {super::avatar_framing::AvatarFramingControls {disabled:busy()||installing}}
                    if !current.enabled && !installing {button {class:"camera-avatar-repair",r#type:"button",disabled:busy(),onclick:move |_|avatar_command("begin_camera_avatar_download",serde_json::json!({}),busy,error),"Repair tracker"}}
                }
                if let Some(message)=current.error {p {class:"camera-panel-error",role:"alert","{message}"}}
                if let Some(message)=job.error {p {class:"camera-panel-error",role:"alert","{message}"}}
            }
            if !error().is_empty(){p {class:"camera-panel-error",role:"alert","{error}"}}
            }
        }
    }
}
fn avatar_command(
    command: &'static str,
    args: serde_json::Value,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
) {
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        let result = serde_wasm_bindgen::from_value::<Ack>(
            invoke(command, serde_wasm_bindgen::to_value(&args).unwrap()).await,
        );
        if !result.as_ref().is_ok_and(|r| r.ok) {
            error.set(
                result
                    .ok()
                    .and_then(|r| r.error)
                    .unwrap_or_else(|| "Could not update avatar. Try again.".into()),
            );
        }
        busy.set(false);
    });
}
