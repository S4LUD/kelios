use super::*;
use kelios_project::{VoxCpmMode,VoxCpmOptions};
#[path="voice_device_controls.rs"] mod voice_device_controls;
use voice_device_controls::VoiceDeviceControls;

#[derive(Clone,Copy,PartialEq)]
pub(super) struct VoxState {
    open:Signal<bool>,
    mode:Signal<String>,description:Signal<String>,reference:Signal<Option<ReferenceInfo>>,
    transcript:Signal<String>,consent:Signal<bool>,choosing:Signal<bool>,installed:Signal<Option<bool>>,
    installation:Signal<InstallStatus>,install_epoch:Signal<u64>,
    device:Signal<String>,gpu_index:Signal<String>,low_vram:Signal<bool>,gpu_ready:Signal<bool>,
    gpus:Signal<Vec<voice_device_controls::Gpu>>,
}
#[derive(Clone,Deserialize,PartialEq,Default)]
struct InstallStatus {state:String,completed:u64,total:u64,elapsed_seconds:u64,error:Option<String>,#[serde(default)]pack_id:String,#[serde(default)]file_index:u64,#[serde(default)]file_count:u64,#[serde(default)]bytes_per_second:u64}
impl InstallStatus {
    fn active(&self)->bool {matches!(self.state.as_str(),"choosing"|"preparing"|"copying"|"finishing"|"downloading"|"extracting"|"verifying"|"retrying")}
    fn title(&self)->&str {match self.state.as_str(){"choosing"=>"Choose the pack folder…","preparing"=>"Checking pack contents…","copying"=>"Copying and verifying…","finishing"=>"Finishing installation…","downloading"=>"Downloading…","retrying"=>"Connection interrupted. Retrying…","extracting"=>"Extracting…","verifying"=>"Verifying…",_=>"Installing offline pack…"}}
    fn elapsed(&self)->String{format!("{}:{:02}",self.elapsed_seconds/60,self.elapsed_seconds%60)}
    fn percent(&self)->u64 {if self.total==0 {0}else{self.completed.saturating_mul(100).checked_div(self.total).unwrap_or(0).min(100)}}
}

/// A non-modal indicator survives closing the voiceover dialog and changing
/// tracks. It never owns or cancels the app-wide native installation.
#[component]
pub(super) fn InstallNotice()->Element {
    let mut status=use_signal(InstallStatus::default);
    let mut observed=use_signal(||false);
    let mut dismissed=use_signal(||false);
    use_effect(move||{spawn(async move{
        loop {
            let result=caption_call::<InstallStatus>("get_editor_offline_pack_activity",serde_json::json!({})).await;
            if status.try_read().is_err(){break;}
            if let Ok(next)=result {
                if next.pack_id=="avatar" {sleep_ms(1000).await;continue;}
                if next.active(){observed.set(true);dismissed.set(false);}
                if (next.active() || status.peek().state!=next.state) && *status.peek()!=next {status.set(next);}
            }
            sleep_ms(1000).await;
        }
    });});
    let current=status();
    let name=match current.pack_id.as_str(){"kokoro"=>"Kokoro","captions"=>"Caption engine","voxcpm2-story"=>"Story runtime","voxcpm2-gpu"=>"GPU runtime",_=>"VoxCPM2"};
    let caption=if current.active(){format!("{name} · {} · {} elapsed",current.title(),current.elapsed())}
        else if current.state=="ready" {format!("{name} is ready to use")}
        else if current.state=="failed" {format!("{name} installation failed. Reopen its dialog for details.")}
        else {format!("{name} installation canceled")};
    rsx! {
        if observed() && !dismissed() {
            aside {class:"voice-pack-install-notice",aria_label:"Voice pack installation",
                p {role:"status",aria_live:"polite","{caption}"}
                if current.active() && current.total>0 && matches!(current.state.as_str(),"downloading"|"copying") {progress {value:current.completed.min(current.total),max:current.total,aria_label:"Voice pack installation progress"}}
                if current.pack_id!="captions"{button {r#type:"button",onclick:move |_|{dismissed.set(true);super::request_voiceover(None);},"Open voiceover"}}
                if !current.active(){button {r#type:"button",aria_label:"Dismiss installation notification",onclick:move |_|dismissed.set(true),"Dismiss"}}
            }
        }
    }
}
#[derive(Clone,Deserialize,PartialEq)]
struct ReferenceInfo {id:String,name:String}

#[cfg(test)]
mod install_status_tests {
    use super::*;
    #[test]
    fn progress_and_elapsed_are_bounded_and_phases_are_explicit(){
        let mut status=InstallStatus{state:"copying".into(),completed:50,total:100,elapsed_seconds:125,error:None,..Default::default()};
        assert!(status.active());assert_eq!(status.percent(),50);assert_eq!(status.elapsed(),"2:05");
        status.completed=u64::MAX;assert_eq!(status.percent(),100);
        status.total=0;assert_eq!(status.percent(),0);
        for phase in ["choosing","preparing","copying","finishing"]{status.state=phase.into();assert!(status.active());}
        for phase in ["idle","ready","failed","canceled"]{status.state=phase.into();assert!(!status.active());}
    }
}
impl VoxState {
    fn mode(self)->String {(self.mode)()}
    fn description(self)->String {(self.description)()}
    fn reference(self)->Option<ReferenceInfo> {(self.reference)()}
    fn transcript(self)->String {(self.transcript)()}
    fn consent(self)->bool {(self.consent)()}
    fn choosing(self)->bool {(self.choosing)()}
    fn installed(self)->Option<bool> {(self.installed)()}
    pub fn installing(self)->bool {(self.installation)().active()}
    pub fn needs_story_runtime(self)->bool {!(self.gpu_ready)() && matches!((self.device)().as_str(),"cpu"|"auto")}
    pub fn use_cpu(mut self){self.device.set("cpu".into());}
    pub fn apply_assistant_draft(mut self,mode:Option<&str>,guidance:Option<&str>){
        self.mode.set(match mode.unwrap_or("narration"){"voice_design"=>"design","controllable_cloning"=>"clone","ultimate_cloning"=>"ultimate",_=>"narration"}.into());
        self.description.set(guidance.unwrap_or_default().into());
        // A draft never inherits consent or reference audio from an old job.
        if let Some(reference)=self.reference.peek().clone() {
            spawn(async move {let _=caption_call::<serde_json::Value>("clear_editor_voice_reference",serde_json::json!({"referenceId":reference.id})).await;});
        }
        self.consent.set(false);self.reference.set(None);self.transcript.set(String::new());
    }
    pub fn uses_gpu(self)->bool {(self.device)()!="cpu"}
    pub fn restore(mut self,options:VoxCpmOptions,name:Option<String>){
        self.mode.set(serde_json::to_value(options.mode).unwrap().as_str().unwrap().into());
        self.description.set(options.description);self.transcript.set(options.reference_text);self.consent.set(options.consent);
        self.reference.set(options.reference_id.map(|id|ReferenceInfo{id,name:name.unwrap_or_else(||"Voice reference".into())}));
        self.device.set(serde_json::to_value(options.execution.device).unwrap().as_str().unwrap().into());
        self.gpu_index.set(options.execution.gpu_index.to_string());self.low_vram.set(options.execution.low_vram);
    }
    pub fn options(self)->VoxCpmOptions {
        let mode=match self.mode().as_str(){"design"=>VoxCpmMode::Design,"clone"=>VoxCpmMode::Clone,"ultimate"=>VoxCpmMode::Ultimate,_=>VoxCpmMode::Narration};
        let cloning=matches!(mode,VoxCpmMode::Clone|VoxCpmMode::Ultimate);
        VoxCpmOptions{mode,description:if mode==VoxCpmMode::Narration{String::new()}else{self.description()},
            reference_id:if cloning{self.reference().map(|r|r.id)}else{None},
            reference_text:if mode==VoxCpmMode::Ultimate{self.transcript()}else{String::new()},consent:cloning&&self.consent(),
            execution:kelios_project::VoiceExecution{device:match (self.device)().as_str(){"cpu"=>kelios_project::VoiceDevice::Cpu,"gpu"=>kelios_project::VoiceDevice::Gpu,"hybrid"=>kelios_project::VoiceDevice::Hybrid,_=>kelios_project::VoiceDevice::Auto},
                gpu_index:(self.gpu_index)().parse().unwrap_or(0),low_vram:(self.low_vram)()}}
    }
    pub fn ready(self)->bool {self.installed()==Some(true) && !self.choosing() && !self.installing() && self.options().validate().is_ok()
        && (!matches!((self.device)().as_str(),"gpu"|"hybrid") || (self.gpu_ready)())}
}
pub(super) fn use_vox_state(open:Signal<bool>,engine:Signal<String>,retain:Signal<bool>)->VoxState {
    let saved=use_hook(||web_sys::window().and_then(|w|w.local_storage().ok().flatten()).and_then(|s|s.get_item("kelios.voice.execution.v1").ok().flatten())
        .and_then(|s|serde_json::from_str::<kelios_project::VoiceExecution>(&s).ok()).unwrap_or_default());
    let saved_device=serde_json::to_value(saved.device).unwrap().as_str().unwrap_or("auto").to_owned();
    let mut state=VoxState{open,mode:use_signal(||"narration".into()),description:use_signal(String::new),reference:use_signal(||None),
        transcript:use_signal(String::new),consent:use_signal(||false),choosing:use_signal(||false),installed:use_signal(||None),
        installation:use_signal(InstallStatus::default),install_epoch:use_signal(||0),
        device:use_signal(||saved_device),gpu_index:use_signal(||saved.gpu_index.to_string()),low_vram:use_signal(||saved.low_vram),gpu_ready:use_signal(||false),
        gpus:use_signal(voice_device_controls::load_cached_gpus)};
    use_effect(move||{
        let _=open();
        spawn(async move{
            if let Ok(list)=caption_call::<Vec<voice_device_controls::Gpu>>("get_editor_voice_devices",serde_json::json!({})).await {
                if state.gpus.try_read().is_ok() {
                    voice_device_controls::store_cached_gpus(&list);
                    state.gpus.set(list);
                }
            }
            if let Ok(pack)=caption_call::<super::offline_pack_controls::PackState>("get_editor_offline_pack_status",serde_json::json!({"packId":"voxcpm2-gpu"})).await {
                if state.gpu_ready.try_read().is_ok() {
                    state.gpu_ready.set(pack.installed && pack.supported);
                }
            }
        });
    });
    use_effect(move||{
        let execution=kelios_project::VoiceExecution{device:match (state.device)().as_str(){"cpu"=>kelios_project::VoiceDevice::Cpu,"gpu"=>kelios_project::VoiceDevice::Gpu,"hybrid"=>kelios_project::VoiceDevice::Hybrid,_=>kelios_project::VoiceDevice::Auto},gpu_index:(state.gpu_index)().parse().unwrap_or(0),low_vram:(state.low_vram)()};
        if let Some(storage)=web_sys::window().and_then(|w|w.local_storage().ok().flatten()){let _=storage.set_item("kelios.voice.execution.v1",&serde_json::to_string(&execution).unwrap());}
    });
    use_effect(move||{
        if !open() || engine()!="voxcpm2" {return;}
        let epoch=(state.install_epoch)();
        state.installed.set(None);
        spawn(async move{
            loop {
                let result=caption_call::<InstallStatus>("get_editor_voxcpm_install_status",serde_json::json!({})).await;
                if open.try_read().ok().is_none_or(|v|!*v) || engine.try_read().ok().is_none_or(|v|v.as_str()!="voxcpm2")
                    || state.install_epoch.try_read().ok().is_none_or(|v|*v!=epoch){break;}
                match result {
                    Ok(status)=>{let active=status.active();state.installed.set(Some(status.state=="ready"));state.installation.set(status);if !active{break;}}
                    Err(message)=>{state.installed.set(Some(false));state.installation.set(InstallStatus{state:"failed".into(),error:Some(message),..Default::default()});break;}
                }
                sleep_ms(500).await;
            }
        });
    });
    // Reference audio is temporary and never serialized into the project.
    use_effect(move||{
        if open() || retain(){return;}
        let reference=state.reference.peek().clone();
        if let Some(reference)=reference {
            state.reference.set(None);state.consent.set(false);state.transcript.set(String::new());
            spawn(async move{let _=caption_call::<serde_json::Value>("clear_editor_voice_reference",serde_json::json!({"referenceId":reference.id})).await;});
        }
    });
    use_drop(move||{
        if let Some(reference)=state.reference.peek().clone(){spawn(async move{let _=caption_call::<serde_json::Value>("clear_editor_voice_reference",serde_json::json!({"referenceId":reference.id})).await;});}
    });
    state
}
#[component]
pub(super) fn VoxControls(mut state:VoxState,disabled:bool,mut error:Signal<String>)->Element {
    let cloning=matches!(state.mode().as_str(),"clone"|"ultimate");
    let installation=(state.installation)();
    let options=state.options();
    let description_count=options.description.chars().count();
    let transcript_count=options.reference_text.chars().count();
    let description_error=VoxCpmOptions::validate_description(&options.description).err();
    let transcript_error=VoxCpmOptions::validate_reference_text(&options.reference_text).err();
    let options_error=if description_error.is_none() && transcript_error.is_none(){options.validate().err()}else{None};
    rsx! {
        div {class:"voiceover-advanced",
            VoiceDeviceControls {state,disabled}
            p {class:"voiceover-note",role:"status",
                if installation.active(){"Installing VoxCPM2…"}else{match state.installed(){None=>"Checking offline pack…",Some(false)=>"VoxCPM2 not installed",Some(true)=>"Offline · 30 languages · 48 kHz"}}
            }
            if installation.active() {
                div {class:"voiceover-progress voice-pack-progress",role:"status",aria_live:"polite",
                    div {class:"context-help-heading",p {"{installation.title()}"} InfoHint {label:"Background installation",text:"You can close this dialog and keep editing. Installation continues in the background; reopen Create voiceover to check progress."}}
                    if installation.total>0 && matches!(installation.state.as_str(),"downloading"|"copying") {
                        progress {value:installation.completed.min(installation.total),max:installation.total,aria_label:"VoxCPM2 installation progress"}
                        p {"{installation.percent()}% · {installation.elapsed()} elapsed"}
                    } else {progress {aria_label:"Preparing VoxCPM2 installation"}p {"{installation.elapsed()} elapsed"}}
                    if installation.state=="downloading" {p {"File {installation.file_index} / {installation.file_count} · {super::offline_pack_controls::size(installation.bytes_per_second)}/s"}}
                    div {class:"voice-pack-actions",
                        button {r#type:"button",class:"secondary compact",onclick:move |_|state.open.set(false),"Continue editing"}
                        button {r#type:"button",class:"secondary compact",onclick:move |_|{spawn(async move{if let Err(e)=caption_call::<bool>("cancel_editor_voxcpm_install",serde_json::json!({})).await {if let Ok(mut value)=error.try_write(){*value=e;}}});},"Cancel installation"}
                    }
                }
            }
            if let Some(ref message)=installation.error {p {class:"editor-caption-form-error",role:"alert","{message}"}}
            if installation.state=="canceled" {p {class:"voiceover-note","Installation canceled. No incomplete pack was activated."}}
            if state.installed()==Some(false) && !installation.active() {
                super::offline_pack_controls::OfflinePackControl {pack_id:"voxcpm2",enabled:state.open,show_progress:false,
                    on_ready:move |ready|state.installed.set(Some(ready)),
                    on_started:move |_|{error.set(String::new());state.install_epoch.set((state.install_epoch)().wrapping_add(1));}}
                p {class:"voiceover-note","Only import trusted packs (executable code)."}
                button {r#type:"button",class:"secondary compact",disabled:disabled||state.choosing(),
                    onclick:move |_|{
                        state.choosing.set(true);error.set(String::new());
                        spawn(async move{
                            let result=caption_call::<bool>("install_editor_voxcpm_pack",serde_json::json!({})).await;
                            if state.choosing.try_read().is_err(){return;}
                            state.choosing.set(false);
                            match result{Ok(_)=>{state.install_epoch.set((state.install_epoch)().wrapping_add(1));},Err(e)=>error.set(e)}
                        });
                    },if state.choosing(){"Opening pack folder…"}else{"Import existing pack…"}
                }
            }
            label {class:"voiceover-script-label","Mode",
                SettingsSelect {aria_label:"VoxCPM2 mode",selected:state.mode,disabled:disabled||state.choosing(),
                    options:vec![("narration".into(),"Narration · automatic expression".into()),("design".into(),"Voice Design".into()),("clone".into(),"Controllable Cloning".into()),("ultimate".into(),"Ultimate Cloning · audio + transcript".into())],
                    on_change:move |_|{error.set(String::new());}}
            }
            if state.mode()!="narration" {
                label {class:"voiceover-script-label",if state.mode()=="design"{"Describe the voice"}else{"Delivery guidance (optional)"},
                    textarea {class:"app-text-field",rows:"3",value:"{state.description}",disabled,
                        aria_describedby:"vox-description-help vox-description-error",aria_invalid:description_error.is_some(),
                        placeholder:"Warm, gentle storyteller, slower pace",oninput:move|e|state.description.set(e.value())}
                }
                div {id:"vox-description-help",class:"voiceover-script-meta",
                    span {"Maximum 500 characters. Use one line; no tabs or parentheses."}
                    span {"{description_count} / {VoxCpmOptions::DESCRIPTION_MAX_CHARS}"}
                }
                p {id:"vox-description-error",class:"editor-caption-form-error",aria_live:"polite",
                    if let Some(ref message)=description_error {"{message}"}
                }
            }
            if cloning {
                button {r#type:"button",class:"secondary compact",disabled:disabled||state.choosing(),
                    onclick:move |_|{
                        state.choosing.set(true);error.set(String::new());
                        spawn(async move{
                            let result=caption_call::<Option<ReferenceInfo>>("choose_editor_voice_reference",serde_json::json!({})).await;
                            if let Ok(mut choosing)=state.choosing.try_write(){*choosing=false;}
                            if state.open.try_read().ok().is_none_or(|open|!*open) {
                                if let Ok(Some(info))=result {let _=caption_call::<serde_json::Value>("clear_editor_voice_reference",serde_json::json!({"referenceId":info.id})).await;}
                                return;
                            }
                            if state.choosing.try_read().is_err(){return;}
                            match result {Ok(Some(info))=>{state.reference.set(Some(info));state.consent.set(false);state.transcript.set(String::new());},Ok(None)=>{},Err(e)=>error.set(e)}
                        });
                    },if state.choosing(){"Preparing reference…"}else{"Choose reference audio…"}
                }
                if let Some(reference)=state.reference(){p {class:"voiceover-reference-name","{reference.name}"}}
                div {class:"voiceover-note voiceover-note-with-help",
                    span {"Reference: 1–30 seconds"}
                    InfoHint {label:"Voice reference audio",text:"Use a clear clip. It is converted locally to 16 kHz mono and kept temporarily for this generation and retry. No upload."}
                }
                label {class:"creator-consent",input {r#type:"checkbox",checked:state.consent(),disabled,
                    onchange:move|e|state.consent.set(e.checked())},"I own this voice or have permission to clone it."}
                if state.mode()=="ultimate" {
                    label {class:"voiceover-script-label","Exact reference transcript",
                        textarea {class:"app-text-field",rows:"3",value:"{state.transcript}",disabled,
                            aria_describedby:"vox-transcript-help vox-transcript-error",aria_invalid:transcript_error.is_some(),
                            placeholder:"The exact words spoken in the reference clip—not your new script.",oninput:move|e|state.transcript.set(e.value())}
                    }
                    p {id:"vox-transcript-help",class:"voiceover-script-meta","{transcript_count} / {VoxCpmOptions::REFERENCE_MAX_CHARS} characters · Line breaks allowed"}
                    p {id:"vox-transcript-error",class:"editor-caption-form-error",aria_live:"polite",
                        if let Some(ref message)=transcript_error {"{message}"}
                    }
                }
            }
            if let Some(message)=options_error {p {class:"editor-caption-form-error",role:"status","{message}"}}
            div {class:"voiceover-note voiceover-note-with-help",
                span {"Large model · Speed depends on your device"}
                InfoHint {label:"VoxCPM2",text:"Language is inferred from your text. Expression and cloning accuracy vary; review the result. Use voices you own or have permission to clone. CPU and hybrid generation can be slow; GPU mode still needs enough available memory for its assigned model components."}
            }
        }
    }
}
