use super::*;
use automatic_captions::caption_call;
#[derive(Deserialize, Clone)]
struct Item {
    name: String,
    format: String,
    state: String,
    progress: u64,
    error: Option<String>,
    destination: String,
}
#[derive(Deserialize, Clone)]
struct Queue {
    id: String,
    finished: bool,
    items: Vec<Item>,
}
#[derive(Deserialize, Clone)]
struct SocialPreview {
    format: String,
    image: String,
}
fn show_batch_action(selected_count:usize,has_queue:bool)->bool {selected_count>0 || has_queue}
#[component]
pub(super) fn BatchExport(paths: Vec<String>, disabled: bool, #[props(default)] launch:Option<Signal<bool>>,#[props(default)] hide_trigger:bool) -> Element {
    let mut open = use_signal(|| false);
    let mut quality = use_signal(|| "high".to_owned());
    let drafts=try_consume_context::<ai_workflows::WorkflowDrafts>();
    use_effect(move ||{if let Some(mut launch)=launch {if launch(){launch.set(false);if let Some(mut drafts)=drafts {if let Some(value)=(drafts.batch_quality)(){drafts.batch_quality.set(None);quality.set(value);}}open.set(true);}}});
    let mut source = use_signal(|| true);
    let mut wide = use_signal(|| false);
    let mut square = use_signal(|| false);
    let mut portrait = use_signal(|| false);
    let mut approve = use_signal(|| false);
    let mut starting = use_signal(|| false);
    let mut canceling = use_signal(|| false);
    let mut status = use_signal(|| None::<Queue>);
    let mut error = use_signal(String::new);
    let mut previews = use_signal(Vec::<SocialPreview>::new);
    let mut previewing = use_signal(|| false);
    let mut preview_epoch = use_signal(|| 0u64);
    let formats_now = [
        ("source", source()),
        ("wide", wide()),
        ("square", square()),
        ("portrait", portrait()),
    ]
    .into_iter()
    .filter(|(_, yes)| *yes)
    .map(|(f, _)| f.to_owned())
    .collect::<Vec<_>>();
    let watched_paths = paths.clone();
    use_effect(use_reactive!(|(watched_paths, formats_now)| {
        let _ = (&watched_paths, &formats_now);
        approve.set(false);
        previews.set(Vec::new());
        let next = preview_epoch.peek().wrapping_add(1);
        preview_epoch.set(next);
    }));
    use_effect(move || {
        let show = open();
        let _ = document::eval(&format!(
            "requestAnimationFrame(()=>{{const d=document.getElementById('batch-export-dialog');if(d){{if({show}&&!d.open)d.showModal();else if(!{show}&&d.open)d.close();}}}});"
        ));
    });
    use_future(move || async move {
        loop {
            if let Ok(next) =
                caption_call::<Option<Queue>>("get_batch_export_status", serde_json::json!({}))
                    .await
            {
                status.set(next);
            }
            sleep_ms(if status.read().as_ref().is_some_and(|s| !s.finished) {
                400
            } else {
                2000
            })
            .await;
        }
    });
    let running = status.read().as_ref().is_some_and(|s| !s.finished);
    let needs_crop = wide() || square() || portrait();
    let count = paths.len();
    rsx! {
        if !hide_trigger && show_batch_action(count,status().is_some()) {
            button {class:"project-batch-export",r#type:"button",title:if running || count==0{"View export queue"}else{"Batch export selected projects"},disabled,
                onclick:move |_|{error.set(String::new());open.set(true);},
                ArrowUpRight {size:16,stroke_width:2}
                if running {"Queue"}else if count==0 {"Results"}else{"Export"}
            }
        }
        AppDialog {id:"batch-export-dialog",title:"Batch export",close_disabled:false,on_close:move |_|open.set(false),
            div {class:"app-dialog-body",
                if !running {
                    p {"{count} selected projects"}
                    label {"Quality",select {value:"{quality}",onchange:move|e|quality.set(e.value()),option {value:"standard","Standard"}option {value:"high","High"}option {value:"original","Source resolution"}}}
                    fieldset {legend {"Output formats"}
                        label {class:"creator-consent",input {r#type:"checkbox",checked:source(),onchange:move|e|source.set(e.checked())},"Original layout"}
                        label {class:"creator-consent",input {r#type:"checkbox",checked:wide(),onchange:move|e|wide.set(e.checked())},"16:9"}
                        label {class:"creator-consent",input {r#type:"checkbox",checked:square(),onchange:move|e|square.set(e.checked())},"Square"}
                        label {class:"creator-consent",input {r#type:"checkbox",checked:portrait(),onchange:move|e|portrait.set(e.checked())},"Portrait"}
                    }
                    if needs_crop {
                        button {disabled:previewing()||count==0,onclick:{let preview_paths=paths.clone();move |_|{let Some(path)=preview_paths.first().cloned()else{return;};previewing.set(true);error.set(String::new());let version=preview_epoch();let formats=[("wide",wide()),("square",square()),("portrait",portrait())].into_iter().filter(|(_,yes)|*yes).map(|(f,_)|f).collect::<Vec<_>>();
                            spawn(async move{match caption_call::<Vec<SocialPreview>>("preview_social_versions",serde_json::json!({"path":path,"formats":formats})).await{Ok(images) if version==preview_epoch()=>previews.set(images),Err(e) if version==preview_epoch()=>error.set(e),_=>{}}previewing.set(false);});
                        }},if previewing(){"Rendering previews…"}else{"Preview first selected project"}}
                        div {class:"creator-social-previews",aria_label:"Output aspect previews",
                            for preview in previews(){figure {img {src:"{preview.image}",alt:"{preview.format} output preview"}figcaption {"{preview.format}"}}}
                        }
                        InfoHeading {label:"Social export framing",text:"Crops around the first Smart Zoom focus, or center if none exists. This is not subject detection. Camera placement and captions stay within the canvas. Review each output; saved projects remain unchanged."}
                        label {class:"creator-consent",input {r#type:"checkbox",checked:approve(),disabled:previews().is_empty(),onchange:move|e|approve.set(e.checked())},"I reviewed the sample framing and approve these layouts for the selected projects."}
                    }
                }
                if let Some(queue)=status() {
                    div {class:"creator-candidate-list",for (index,item) in queue.items.into_iter().enumerate() {article {class:"creator-candidate",strong {"{item.name} · {item.format}"}
                        p {"{item.state}"}progress {value:item.progress,max:1000}
                        if let Some(problem)=item.error {small {"{problem}"}}
                        if item.state=="complete" {small {"{item.destination}"}}
                        if matches!(item.state.as_str(),"queued"|"running") {
                            button {onclick:{let id=queue.id.clone();move |_|{let id=id.clone();spawn(async move{let args=serde_wasm_bindgen::to_value(&serde_json::json!({"requestId":id,"index":index})).unwrap();let _=invoke("cancel_batch_export_item",args).await;});}},"Cancel job"}
                        }
                        if queue.finished && matches!(item.state.as_str(),"failed"|"canceled") {
                            button {disabled:starting(),onclick:{let id=queue.id.clone();move |_|{let id=id.clone();starting.set(true);spawn(async move{let result=caption_call::<String>("retry_batch_export",serde_json::json!({"requestId":id,"index":index})).await;if starting.try_read().is_err(){return;}if let Err(e)=result{error.set(e);}starting.set(false);});}},"Retry job"}
                        }
                    }}}
                }
                if !error().is_empty(){p {role:"alert",class:"editor-caption-form-error","{error}"}}
            }
            footer {button {onclick:move |_|open.set(false),"Close"}
                if running {
                    button {disabled:canceling(),onclick:move |_|{let Some(queue)=status()else{return;};canceling.set(true);spawn(async move{
                        let args=serde_wasm_bindgen::to_value(&serde_json::json!({"requestId":queue.id})).unwrap();let _=invoke("cancel_batch_export",args).await;canceling.set(false);
                    });},if canceling(){"Canceling…"}else{"Cancel queue"}}
                } else {
                    button {class:"app-primary-action",disabled:starting()||count==0||!(source()||needs_crop)||(needs_crop&&!approve()),onclick:move |_|{
                        let paths=paths.clone();let formats=[("source",source()),("wide",wide()),("square",square()),("portrait",portrait())].into_iter().filter(|(_,enabled)|*enabled).map(|(value,_)|value).collect::<Vec<_>>();
                        starting.set(true);error.set(String::new());spawn(async move{
                            match caption_call::<String>("start_batch_export",serde_json::json!({"paths":paths,"formats":formats,"quality":quality(),"approveReframing":approve()})).await {Ok(_)=>{},Err(e)=>error.set(e)}starting.set(false);
                        });
                    },if starting(){"Preparing…"}else{"Choose folder and export"}}
                }
            }
        }
    }
}
#[cfg(test)]
mod batch_action_tests {
    use super::*;
    #[test]
    fn irrelevant_export_action_is_hidden_but_existing_queue_stays_accessible() {
        assert!(!show_batch_action(0,false));assert!(show_batch_action(2,false));
        assert!(show_batch_action(0,true));assert!(show_batch_action(2,true));
    }
}
