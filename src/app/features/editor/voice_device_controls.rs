use super::*;

#[derive(Clone,Serialize,Deserialize,PartialEq)]
pub(super) struct Gpu {pub index:u16,pub name:String,pub total_mb:u64,pub free_mb:u64}

pub(super) fn load_cached_gpus()->Vec<Gpu> {
    web_sys::window().and_then(|w|w.local_storage().ok().flatten())
        .and_then(|s|s.get_item("kelios.voice.gpus.v1").ok().flatten())
        .and_then(|s|serde_json::from_str::<Vec<Gpu>>(&s).ok()).unwrap_or_default()
}

pub(super) fn store_cached_gpus(list:&[Gpu]) {
    if !list.is_empty() {
        if let Some(storage)=web_sys::window().and_then(|w|w.local_storage().ok().flatten()) {
            let _=storage.set_item("kelios.voice.gpus.v1",&serde_json::to_string(list).unwrap_or_default());
        }
    }
}

#[component]
pub(super) fn VoiceDeviceControls(mut state:VoxState,disabled:bool)->Element {
    let mut detecting=use_signal(||false);
    let mut error=use_signal(String::new);
    use_effect(move||{
        let show=(state.open)();
        if !show||disabled||*detecting.peek(){return;}
        detecting.set(true);
        spawn(async move {
            let result=caption_call::<Vec<Gpu>>("get_editor_voice_devices",serde_json::json!({})).await;
            if state.gpus.try_read().is_err(){return;}
            detecting.set(false);
            match result {
                Ok(list)=>{
                    store_cached_gpus(&list);
                    state.gpus.set(list);
                }
                Err(message)=>error.set(message),
            }
        });
    });
    let device=(state.device)();
    let gpus=(state.gpus)();
    let choices=if gpus.is_empty(){vec![((state.gpu_index)(),format!("GPU {}",(state.gpu_index)()))]}
        else{gpus.iter().map(|gpu|(gpu.index.to_string(),format!("{} · {} MB available",gpu.name,gpu.free_mb))).collect()};
    rsx! {
        div {class:"voiceover-device-controls",
            label {"Processing device",SettingsSelect {aria_label:"Voice processing device",selected:state.device,disabled,
                options:vec![("auto".into(),"Auto".into()),("cpu".into(),"CPU".into()),("gpu".into(),"GPU".into()),("hybrid".into(),"CPU + GPU".into())]}}
            if device!="cpu" {
                label {"GPU",SettingsSelect {aria_label:"Voice generation GPU",selected:state.gpu_index,disabled:disabled||(detecting()&&gpus.is_empty()),options:choices}}
                label {class:"voiceover-story-toggle",
                    input {r#type:"checkbox",aria_label:"Lower VRAM usage",checked:(state.low_vram)(),disabled,onchange:move |event|state.low_vram.set(event.checked())}
                    span {"Lower VRAM usage"}
                    InfoHint {label:"Lower VRAM usage",text:"Uses smaller generation caches and CPU audio decoding. CPU + GPU also keeps the main language model on CPU. Low VRAM does not prevent trying GPU mode."}
                }
                if !(state.gpu_ready)() {
                    if device=="auto" {
                        details {summary {"Enable GPU acceleration"}
                            super::super::offline_pack_controls::OfflinePackControl {pack_id:"voxcpm2-gpu",enabled:state.open,on_ready:move |ready|state.gpu_ready.set(ready)}
                        }
                    } else {
                        super::super::offline_pack_controls::OfflinePackControl {pack_id:"voxcpm2-gpu",enabled:state.open,on_ready:move |ready|state.gpu_ready.set(ready)}
                    }
                }
                if !error().is_empty(){p {class:"voiceover-note",role:"status","{error}"}}
            }
        }
    }
}
