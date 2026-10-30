use super::*;
use automatic_captions::caption_call;
#[derive(Clone, Deserialize, Default, PartialEq)]
struct Segment {
    id: u64,
    source: String,
    start_ms: u64,
    end_ms: u64,
    text: String,
}
#[derive(Clone, Deserialize, Default)]
struct Snapshot {
    id: Option<String>,
    phase: String,
    elapsed_ms: u64,
    segments: Vec<Segment>,
    total: usize,
    partial_mic: String,
    partial_system: String,
    error: Option<String>,
    warning: Option<String>,
    visible: bool,
    revision: u64,
    mic_level: f32,
    system_level: f32,
    saved: bool,
}
impl Snapshot {
    fn active(&self) -> bool {
        matches!(
            self.phase.as_str(),
            "preparing" | "listening" | "paused" | "stopping"
        )
    }
}
#[derive(Clone, Deserialize)]
struct Saved {
    id: String,
    created_ms: u64,
}
#[derive(Clone, Deserialize, Default)]
struct Devices {
    inputs: Vec<Device>,
    outputs: Vec<Device>,
}
#[derive(Clone, Deserialize)]
struct Device {
    id: String,
    name: String,
}
#[derive(Deserialize)]
struct Exported {
    path: Option<String>,
}
fn clock(ms: u64) -> String {
    if ms >= 3_600_000 {
        format!(
            "{:02}:{:02}:{:02}",
            ms / 3_600_000,
            (ms / 60_000) % 60,
            (ms / 1000) % 60
        )
    } else {
        format!("{:02}:{:02}", ms / 60_000, (ms / 1000) % 60)
    }
}
fn date(ms: u64) -> String {
    js_sys::Date::new(&JsValue::from_f64(ms as f64))
        .to_locale_string("default", &JsValue::UNDEFINED)
        .as_string()
        .unwrap_or_default()
}
async fn action(command: &str, args: serde_json::Value) -> Result<(), String> {
    let args =
        serde_wasm_bindgen::to_value(&args).map_err(|_| "Could not prepare transcript action.")?;
    ack_command(command, args).await
}
#[component]
pub(super) fn LiveTranscriptUtility(mut workspace: Signal<String>) -> Element {
    let mut active = use_signal(|| false);
    use_future(move || async move {
        let mut id = None::<String>;
        let mut after = 0;
        loop {
            if let Ok(snapshot) = caption_call::<Snapshot>(
                "get_live_transcript",
                serde_json::json!({"id":id,"after":after}),
            )
            .await
            {
                active.set(snapshot.active());
                id = snapshot.id;
                after = snapshot.total;
            }
            sleep_ms(1000).await;
        }
    });
    rsx! {button {class:if active(){"notes-utility-trigger live-transcript-trigger active"}else{"notes-utility-trigger live-transcript-trigger"},
        title:"Live transcript",aria_label:"Open live transcript",onclick:move |_|workspace.set("live-transcript".into()),
        AudioLines {size:22,stroke_width:2}
    }}
}
#[component]
pub(super) fn LiveTranscriptScreen(workspace: Signal<String>) -> Element {
    rsx! {TranscriptView {workspace:Some(workspace),floating:false}}
}
#[component]
pub(super) fn LiveTranscriptOverlay() -> Element {
    rsx! {TranscriptView {workspace:None,floating:true}}
}

#[component]
fn TranscriptView(workspace: Option<Signal<String>>, floating: bool) -> Element {
    let mut snapshot = use_signal(Snapshot::default);
    let mut segments = use_signal(Vec::<Segment>::new);
    let mut loaded = use_signal(|| false);
    let mut error = use_signal(String::new);
    let mut notice = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let mut microphone = use_signal(|| true);
    let mut system = use_signal(|| true);
    let microphone_device = use_signal(String::new);
    let system_device = use_signal(String::new);
    let mut devices = use_signal(Devices::default);
    let mut saved = use_signal(Vec::<Saved>::new);
    let mut history_selection = use_signal(String::new);
    let mut pack_ready = use_signal(|| false);
    let pack_enabled = use_signal(|| true);
    let mut follow = use_signal(|| true);
    let mut shown = use_signal(|| 100usize);
    use_future(move || async move {
        if !floating {
            if let Ok(value) =
                caption_call::<Devices>("list_audio_devices", serde_json::json!({})).await
            {
                devices.set(value);
            }
            if let Ok(value) =
                caption_call::<Vec<Saved>>("list_live_transcripts", serde_json::json!({})).await
            {
                saved.set(value);
            }
        }
        let mut id = None::<String>;
        let mut after = 0usize;
        let mut previously_active = false;
        loop {
            match caption_call::<Snapshot>(
                "get_live_transcript",
                serde_json::json!({"id":id,"after":after}),
            )
            .await
            {
                Ok(mut value) => {
                    if value.id != id {
                        segments.set(Vec::new());
                        after = 0;
                        shown.set(100);
                        follow.set(true);
                    }
                    id = value.id.clone();
                    history_selection.set(id.clone().unwrap_or_default());
                    let changed = !value.segments.is_empty();
                    if changed {
                        after += value.segments.len();
                        segments.write().append(&mut value.segments);
                    }
                    if !floating && previously_active && !value.active() {
                        if let Ok(items) = caption_call::<Vec<Saved>>(
                            "list_live_transcripts",
                            serde_json::json!({}),
                        )
                        .await
                        {
                            saved.set(items);
                        }
                    }
                    previously_active = value.active();
                    snapshot.set(value);
                    loaded.set(true);
                }
                Err(message) => {
                    error.set(message);
                    loaded.set(true);
                }
            }
            sleep_ms(300).await;
        }
    });
    use_effect(move || {
        let state = snapshot();
        let _ = (state.revision, state.partial_mic, state.partial_system);
        let _ = segments.read().len();
        if follow() {
            let _ = document::eval(
                "requestAnimationFrame(()=>{const e=document.getElementById('live-transcript-copy');if(e)e.scrollTop=e.scrollHeight;});",
            );
        }
    });
    let command = use_callback(move |(name, args): (&'static str, serde_json::Value)| {
        if busy() {
            return;
        }
        busy.set(true);
        error.set(String::new());
        notice.set(String::new());
        spawn(async move {
            let result = action(name, args).await;
            if let Ok(mut pending) = busy.try_write() {
                *pending = false;
            }
            if let Err(message) = result {
                if let Ok(mut target) = error.try_write() {
                    *target = message;
                }
            }
        });
    });
    let start = move |_| {
        if busy() {
            return;
        }
        busy.set(true);
        error.set(String::new());
        notice.set(String::new());
        let options = serde_json::json!({"microphone":microphone(),"system":system(),"microphone_device":microphone_device(),"system_device":system_device()});
        spawn(async move {
            let result = caption_call::<String>(
                "start_live_transcript",
                serde_json::json!({"options":options}),
            )
            .await;
            if let Ok(mut pending) = busy.try_write() {
                *pending = false;
            }
            match result {
                Ok(id) => {
                    if let Ok(mut value) = snapshot.try_write() {
                        value.id = Some(id);
                        value.phase = "preparing".into();
                        value.elapsed_ms = 0;
                        value.partial_mic.clear();
                        value.partial_system.clear();
                    }
                    if let Ok(mut value) = segments.try_write() {
                        value.clear();
                    }
                }
                Err(message) => {
                    if let Ok(mut target) = error.try_write() {
                        *target = message;
                    }
                }
            }
        });
    };
    let export = use_callback(move |format: &'static str| {
        let Some(id) = snapshot.read().id.clone() else {
            return;
        };
        if busy() {
            return;
        }
        busy.set(true);
        error.set(String::new());
        spawn(async move {
            let result = caption_call::<Exported>(
                "export_live_transcript",
                serde_json::json!({"id":id,"format":format}),
            )
            .await;
            if let Ok(mut pending) = busy.try_write() {
                *pending = false;
            }
            match result {
                Ok(Exported { path: Some(_) }) => {
                    if let Ok(mut target) = notice.try_write() {
                        *target = "Exported".into();
                    }
                }
                Ok(_) => {}
                Err(message) => {
                    if let Ok(mut target) = error.try_write() {
                        *target = message;
                    }
                }
            }
        });
    });
    let current = snapshot();
    let active = current.active();
    let stopping = current.phase == "stopping";
    let phase = match current.phase.as_str() {
        "preparing" => "Preparing speech model…",
        "listening" => "Listening",
        "paused" => "Paused",
        "stopping" => "Finishing transcript…",
        "stopped" => "Stopped",
        "error" => "Stopped",
        _ => "Ready",
    };
    let mut entries = segments();
    entries.sort_by_key(|segment| (segment.start_ms, segment.id));
    let begin = entries.len().saturating_sub(shown());
    let controls_busy = busy() || stopping;
    rsx! {
        main {class:if floating{"recording-utility-overlay live-transcript-overlay"}else{"settings-page teleprompter-settings-page live-transcript-page"},
            style:if floating{"--utility-opacity:.85;"}else{""},
            if floating {
                RecordingUtilityOverlayHeader {title:"Live transcript",icon:rsx!{AudioLines {size:15,stroke_width:2}},hide_label:"Hide transcript",
                    on_close:move |_|command.call(("show_live_transcript",serde_json::json!({"visible":false})))}
            }else{
                RecordingUtilityHeader {title:"Live transcript",
                    help:"Captures your microphone and meeting audio locally in English. Source labels identify inputs, not individual speakers. Session time excludes pauses. Finalized text is autosaved; nothing is uploaded.",
                    on_back:move |_|{if let Some(mut workspace)=workspace{workspace.set("recorder".into());}},
                    actions:rsx!{button {class:"app-primary-action",disabled:busy(),
                        onclick:move |_|command.call(("show_live_transcript",serde_json::json!({"visible":!snapshot.read().visible}))),
                        if current.visible{"Hide"}else{"Show transcript"}}}}
            }
            div {class:if floating{"live-transcript-body"}else{"settings-page-content teleprompter-settings-content"},
                section {class:if floating{"live-transcript-content"}else{"settings-panel teleprompter-script-card live-transcript-card"},
                if !floating {h2 {class:"recording-utility-card-title","Transcript"}}
                div {class:"live-transcript-status",role:"status",aria_live:"polite",
                    span {class:if current.phase=="listening"{"live-transcript-dot listening"}else{"live-transcript-dot"}}
                    if matches!(current.phase.as_str(),"preparing"|"stopping"){span {class:"live-transcript-spinner",aria_hidden:"true"}}
                    strong {if loaded(){"{phase}"}else{"Loading…"}}
                    span {class:"live-transcript-elapsed","{clock(current.elapsed_ms)}"}
                }
                if active {
                    div {class:"live-transcript-levels",aria_label:"Transcript audio levels",
                        span {"Mic",meter {min:"0",max:"1",value:current.mic_level.to_string(),aria_label:"Transcript microphone level"}}
                        span {"Meeting",meter {min:"0",max:"1",value:current.system_level.to_string(),aria_label:"Transcript meeting audio level"}}
                    }
                }
                div {id:"live-transcript-copy",class:"live-transcript-copy recording-utility-copy",tabindex:"0",aria_label:"Meeting transcript",
                    onscroll:move |_|{if let Some(element)=web_sys::window().and_then(|w|w.document()).and_then(|d|d.get_element_by_id("live-transcript-copy"))
                        .and_then(|e|e.dyn_into::<web_sys::HtmlElement>().ok()){follow.set(element.scroll_height()-element.scroll_top()-element.client_height()<40);}},
                    if begin>0 {button {class:"live-transcript-earlier",onclick:move |_|{follow.set(false);shown.set(shown().saturating_add(100));},"Show earlier"}}
                    if entries.is_empty()&&current.partial_mic.is_empty()&&current.partial_system.is_empty(){
                        p {class:"live-transcript-empty",if active{"Waiting for speech…"}else{"Your meeting words appear here."}}
                    }
                    for segment in entries.iter().skip(begin) {
                        article {key:"{segment.id}",class:"live-transcript-segment",
                            small {{format!("{} · {}",clock(segment.start_ms),if segment.source=="microphone"{"Microphone"}else{"Meeting audio"})}}
                            p {"{segment.text}"}
                        }
                    }
                    for (label,text) in [("Microphone",current.partial_mic.clone()),("Meeting audio",current.partial_system.clone())] {
                        if !text.is_empty(){article {class:"live-transcript-segment provisional",small {if current.phase=="listening"{"{label} · Speaking"}else{"{label} · Unfinalized"}}p {"{text}"}}}
                    }
                }
                div {class:"teleprompter-script-meta live-transcript-footer",
                    if !floating {span {"English · Offline"}}
                    span {if current.id.is_some(){if current.saved{"Autosaved"}else{"Saving…"}}}
                    if !follow(){button {class:"live-transcript-earlier",onclick:move |_|follow.set(true),"Latest"}}
                    if !notice().is_empty(){span {role:"status","{notice}"}}
                }
                nav {class:if floating{"teleprompter-controls live-transcript-actions"}else{"live-transcript-actions"},aria_label:"Transcript controls",
                    if active {
                        if matches!(current.phase.as_str(),"listening"|"paused") {
                            button {class:"secondary compact",aria_label:if current.phase=="paused"{"Resume"}else{"Pause"},title:if current.phase=="paused"{"Resume"}else{"Pause"},disabled:controls_busy,onclick:move |_|{
                                let value=snapshot();if let Some(id)=value.id{command.call(("control_live_transcript",serde_json::json!({"id":id,"action":if value.phase=="paused"{"resume"}else{"pause"}})));}},
                                if floating {if current.phase=="paused"{Play {size:19,stroke_width:2}}else{Pause {size:19,stroke_width:2}}}else if current.phase=="paused"{"Resume"}else{"Pause"}}
                        }
                        button {class:if floating{"teleprompter-play"}else{"app-primary-action"},aria_label:if current.phase=="preparing"{"Cancel"}else if stopping{"Finishing…"}else{"Stop"},title:if current.phase=="preparing"{"Cancel"}else{"Stop"},disabled:controls_busy,onclick:move |_|{if let Some(id)=snapshot.read().id.clone(){command.call(("control_live_transcript",serde_json::json!({"id":id,"action":"stop"})));}},
                            if floating {Square {size:18,stroke_width:2}}else if current.phase=="preparing"{"Cancel"}else if stopping{"Finishing…"}else{"Stop"}}
                    }else if !floating {
                        button {class:"app-primary-action",disabled:busy()||!pack_ready()||(!microphone()&&!system())||!loaded(),onclick:start,
                            if current.id.is_some(){"New transcript"}else{"Start"}}
                    }
                    if !entries.is_empty(){
                        button {class:"secondary compact",disabled:busy(),onclick:move |_|export.call("txt"),"TXT"}
                        button {class:"secondary compact",disabled:busy(),onclick:move |_|export.call("srt"),"SRT"}
                    }
                }
                }
                if !floating {
                    section {class:"settings-panel teleprompter-options-card",
                        div {class:"format-row teleprompter-option-row",role:"group",aria_label:"Microphone",
                            div {class:"setting-copy",strong {class:"format-label","Microphone"}}
                            div {class:"segmented",
                                button {class:if microphone(){"seg active"}else{"seg"},disabled:active||busy(),onclick:move |_|microphone.set(true),"On"}
                                button {class:if !microphone(){"seg active"}else{"seg"},disabled:active||busy(),onclick:move |_|microphone.set(false),"Off"}
                            }
                        }
                        if microphone(){div {class:"format-row teleprompter-option-row",
                            div {class:"setting-copy",strong {class:"format-label","Mic source"}}
                            SettingsSelect {aria_label:"Transcript microphone",selected:microphone_device,disabled:active||busy(),
                                options:std::iter::once((String::new(),"System default".into())).chain(devices().inputs.into_iter().map(|d|(d.id,d.name))).collect::<Vec<_>>()}
                        }}
                        div {class:"format-row teleprompter-option-row",role:"group",aria_label:"Meeting audio",
                            div {class:"setting-copy",strong {class:"format-label","Meeting audio"}}
                            div {class:"segmented",
                                button {class:if system(){"seg active"}else{"seg"},disabled:active||busy(),onclick:move |_|system.set(true),"On"}
                                button {class:if !system(){"seg active"}else{"seg"},disabled:active||busy(),onclick:move |_|system.set(false),"Off"}
                            }
                        }
                        if system(){div {class:"format-row teleprompter-option-row",
                            div {class:"setting-copy",strong {class:"format-label","Playback device"}}
                            SettingsSelect {aria_label:"Transcript playback device",selected:system_device,disabled:active||busy(),
                                options:std::iter::once((String::new(),"System default".into())).chain(devices().outputs.into_iter().map(|d|(d.id,d.name))).collect::<Vec<_>>()}
                        }}
                        if !saved().is_empty(){div {class:"format-row teleprompter-option-row",
                            div {class:"setting-copy",strong {class:"format-label","Saved transcripts"}}
                            SettingsSelect {aria_label:"Saved transcripts",selected:history_selection,disabled:active||busy(),
                                options:saved().into_iter().map(|item|(item.id,date(item.created_ms))).collect::<Vec<_>>(),
                                unavailable_label:"Choose a transcript",on_change:move |id:String|command.call(("open_live_transcript",serde_json::json!({"id":id})))}
                        }}
                    }
                    narration_creator::offline_pack_controls::OfflinePackControl {pack_id:"captions",enabled:pack_enabled,on_ready:move |ready|pack_ready.set(ready)}
                }
                if let Some(message)=current.warning {p {class:"live-transcript-warning",role:"status","{message}"}}
                if let Some(message)=current.error {p {class:"teleprompter-error",role:"alert","{message}"}}
                if !error().is_empty(){p {class:"teleprompter-error",role:"alert","{error}"}}
                if !floating&&!active&&!microphone()&&!system(){p {class:"live-transcript-warning","Choose at least one audio source."}}
            }
            if floating {span {class:"notes-resize-hint",aria_hidden:"true"}}
        }
    }
}
