use super::*;
#[derive(Clone,Deserialize,Default,PartialEq)]
pub(super) struct PackState {pub installed:bool,pub supported:bool,pub download_bytes_hint:u64,pub job:Option<PackJob>}
#[derive(Clone,Deserialize,Default,PartialEq)]
pub(super) struct PackJob {pub state:String,pub completed:u64,pub total:u64,pub elapsed_seconds:u64,pub error:Option<String>,pub file_index:u64,pub file_count:u64,pub bytes_per_second:u64}
impl PackJob {
    pub fn active(&self)->bool{matches!(self.state.as_str(),"choosing"|"preparing"|"copying"|"finishing"|"downloading"|"extracting"|"verifying"|"retrying")}
    fn title(&self)->&str{match self.state.as_str(){"choosing"=>"Choose the pack folder…","preparing"=>"Preparing installation…","copying"=>"Copying and verifying…","downloading"=>"Downloading…","retrying"=>"Connection interrupted. Retrying…","extracting"=>"Extracting…","verifying"=>"Verifying…","finishing"=>"Installing…",_=>"Installing…"}}
    fn amount(&self)->String{if self.total==0{format!("{} downloaded",size(self.completed))}else{format!("{} / {}",size(self.completed),size(self.total))}}
}
pub(super) fn size(bytes:u64)->String{if bytes>=1_000_000_000{format!("{:.1} GB",bytes as f64/1e9)}else if bytes>=1_000_000{format!("{:.1} MB",bytes as f64/1e6)}else if bytes>=1000{format!("{:.1} KB",bytes as f64/1000.0)}else{format!("{bytes} B")}}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_downloads_and_retries_remain_readable(){
        for (bytes,label) in [(0,"0 B"),(500,"500 B"),(1000,"1.0 KB"),(1_000_000,"1.0 MB"),(5_230_000_000,"5.2 GB")] {assert_eq!(size(bytes),label);}
        for state in ["downloading","retrying","extracting","verifying","copying","finishing"]{assert!(PackJob{state:state.into(),..Default::default()}.active());}
        for state in ["idle","ready","failed","canceled"]{assert!(!PackJob{state:state.into(),..Default::default()}.active());}
        assert_eq!(PackJob{completed:1000,..Default::default()}.amount(),"1.0 KB downloaded");
    }
}

#[component]
pub(in super::super) fn OfflinePackControl(
    pack_id:String,enabled:Signal<bool>,
    #[props(default)] on_ready:Option<EventHandler<bool>>,
    #[props(default)] on_started:Option<EventHandler<()>>,
    #[props(default=true)] show_progress:bool,
)->Element {
    let mut state=use_signal(||None::<PackState>);let mut error=use_signal(String::new);let mut starting=use_signal(||false);
    let mut epoch=use_signal(||0u64);let mut reported=use_signal(||None::<bool>);
    let target=pack_id.clone();
    use_effect(move||{
        if !enabled(){return;}
        let generation=epoch();let id=target.clone();
        spawn(async move{loop{
            let result=caption_call::<PackState>("get_editor_offline_pack_status",serde_json::json!({"packId":id})).await;
            if enabled.try_read().ok().is_none_or(|v|!*v) || epoch.try_read().ok().is_none_or(|v|*v!=generation){break;}
            match result {
                Ok(next)=>{
                    let ready=next.installed && next.supported;
                    if *reported.peek()!=Some(ready){reported.set(Some(ready));if let Some(on_ready)=on_ready{on_ready.call(ready);}}
                    if *state.peek()!=Some(next.clone()){state.set(Some(next));}
                },Err(message)=>{error.set(message);break;}
            }
            sleep_ms(1000).await;
        }});
    });
    let view=state();let installed=view.as_ref().is_some_and(|s|s.installed && s.supported);
    let job=view.as_ref().and_then(|s|s.job.clone()).unwrap_or_default();let active=job.active();
    let begin_id=pack_id.clone();let cancel_id=pack_id;
    rsx! {
        if !installed {
            div {class:"offline-pack-card",
                if let Some(view)=view {
                    if !view.supported {p {class:"voiceover-note","This offline engine currently supports Windows x64."}}
                    else if active {
                        if show_progress {
                            div {class:"voiceover-progress",role:"status",aria_live:"polite",
                                div {class:"context-help-heading",p {"{job.title()}"} InfoHint {label:"Background download",text:"You can close this dialog and keep editing. Installation continues in the background."}}
                                if job.total>0 && matches!(job.state.as_str(),"downloading"|"copying") {progress {max:job.total,value:job.completed.min(job.total),aria_label:"Offline pack progress"}}
                                else {progress {aria_label:"Offline pack progress"}}
                                p {"{job.elapsed_seconds / 60}:{job.elapsed_seconds % 60:02} elapsed"}
                                if job.state=="downloading" {p {"File {job.file_index} / {job.file_count} · {job.amount()} · {size(job.bytes_per_second)}/s"}}
                            }
                            button {r#type:"button",class:"secondary compact",onclick:move |_|{let id=cancel_id.clone();spawn(async move{if let Err(e)=caption_call::<bool>("cancel_editor_offline_pack_download",serde_json::json!({"packId":id})).await {if let Ok(mut value)=error.try_write(){*value=e;}}});},"Cancel installation"}
                        }
                    }else {
                        p {class:"voiceover-note","Download: ~{size(view.download_bytes_hint)} · Offline after installation"}
                        if matches!(begin_id.as_str(),"voxcpm2-story"|"voxcpm2-gpu") {p {class:"voiceover-note","Runtime update only · Reuses your VoxCPM2 model"}}
                        if let Some(message)=job.error {p {role:"alert",class:"editor-caption-form-error","{message}"}}
                        if job.state=="canceled" {p {class:"voiceover-note","Installation canceled. Retry to resume the download."}}
                        button {r#type:"button",class:"app-primary-action",disabled:starting(),onclick:move |_|{
                            starting.set(true);error.set(String::new());let id=begin_id.clone();
                            spawn(async move{
                                let result=caption_call::<bool>("begin_editor_offline_pack_download",serde_json::json!({"packId":id})).await;
                                if starting.try_read().is_err(){return;}
                                starting.set(false);
                                match result {Ok(_)=>{
                                    let previous=state.peek().clone();
                                    if let Some(mut view)=previous {view.job=Some(PackJob{state:"preparing".into(),..Default::default()});state.set(Some(view));}
                                    epoch.set(epoch().wrapping_add(1));if let Some(on_started)=on_started{on_started.call(());}
                                },Err(message)=>error.set(message)}
                            });
                        },if starting(){"Starting…"}else if matches!(job.state.as_str(),"failed"|"canceled"){"Retry download and install"}else{"Download and install"}}
                    }
                }else {p {class:"voiceover-note",role:"status","Checking offline engine…"}}
                if !error().is_empty(){p {role:"alert",class:"editor-caption-form-error","{error}"}}
            }
        }
    }
}
