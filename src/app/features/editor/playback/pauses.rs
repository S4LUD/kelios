use super::*;

fn root()->Option<web_sys::Element> {web_sys::window()?.document()?.get_element_by_id("editor-video-preview")}
pub(crate) fn editor_has_timeline_pauses()->bool {root().is_some_and(|root|root.get_attribute("data-has-timeline-pauses").as_deref()==Some("true"))}
pub(crate) fn editor_timeline_holding()->bool {root().is_some_and(|root|root.has_attribute("data-timeline-hold"))}
thread_local! {static MAP:std::cell::RefCell<Option<(String,std::rc::Rc<kelios_project::PauseMap>)>>=const {std::cell::RefCell::new(None)};}
fn current_map()->Option<std::rc::Rc<kelios_project::PauseMap>> {
    let json=root()?.get_attribute("data-pause-map")?;
    MAP.with(|cache|{let mut cache=cache.borrow_mut();
        if cache.as_ref().is_none_or(|(previous,_)|previous!=&json){*cache=Some((json.clone(),std::rc::Rc::new(serde_json::from_str(&json).ok()?)));}
        cache.as_ref().map(|(_,map)|map.clone())
    })
}
pub(crate) fn begin_pause_at_position(time:f64)->bool {
    let Some(map)=current_map()else{return false;};
    // Replaying a completed project starts at the beginning, including any
    // opening hold; it must not replay only the final pause.
    if time>=map.project_duration_ticks as f64/f64::from(map.ticks_per_second.max(1)){return false;}
    let output=map.output_at((time*f64::from(map.ticks_per_second.max(1))).round().max(0.0) as u64);
    let sample=map.sample(output);
    if sample.hold_index.is_none(){return false;}
    publish_pause_clock(&map,output as f64/f64::from(map.ticks_per_second),sample.project_ticks as f64/f64::from(map.ticks_per_second),sample.hold_index);
    pause_media();true
}
pub(crate) fn request_pause_seek() {
    if let Some(root)=root(){let serial=root.get_attribute("data-pause-seek").and_then(|value|value.parse::<u64>().ok()).unwrap_or(0);
        let _=root.set_attribute("data-pause-seek",&serial.wrapping_add(1).to_string());}
}
pub(crate) fn pause_seek_serial()->u64 {root().and_then(|root|root.get_attribute("data-pause-seek")).and_then(|value|value.parse().ok()).unwrap_or(0)}
pub(crate) fn pause_media() {
    let Some(document)=web_sys::window().and_then(|window|window.document())else{return;};
    if let Ok(elements)=document.query_selector_all("#editor-video-preview video, #editor-video-preview audio") {
        for index in 0..elements.length(){if let Some(media)=elements.item(index).and_then(|node|node.dyn_into::<web_sys::HtmlMediaElement>().ok()) {
            let _=media.pause();
        }}
    }
}
pub(crate) fn release_pause_frame(time:f64) {
    let Some(media)=editor_preview_media()else{return;};
    let Some(root)=root()else{return;};
    let target=format!("{}:{}:{}:{}",root.get_attribute("data-timeline-hold").unwrap_or_default(),
        time,pause_seek_serial(),root.get_attribute("data-replay-generation").unwrap_or_default());
    if media.get_attribute("data-pause-frame-target").as_deref()!=Some(target.as_str()) {
        if media.seeking()||media.ready_state()<2{return;}
        // Reconcile once after queued play requests settle. Some sources have
        // a nonzero first presentation timestamp: repeatedly seeking to zero
        // would prevent their decoded opening frame from ever being released.
        seek_editor_media_to_timeline(time,false);
        let _=media.set_attribute("data-pause-frame-target",&target);
        return;
    }
    release_editor_preview_frame(&media);
}
pub(crate) fn publish_pause_clock(map:&kelios_project::PauseMap,output:f64,project:f64,hold:Option<usize>) {
    let ticks=f64::from(map.ticks_per_second.max(1));
    if let Some(root)=root(){
        let _=root.set_attribute("data-pause-output-time",&output.to_string());
        let _=root.set_attribute("data-pause-project-time",&project.to_string());
        let _=root.set_attribute("data-pause-output-duration",&(map.output_duration_ticks as f64/ticks).to_string());
        if let Some(index)=hold {let _=root.set_attribute("data-timeline-hold",&map.spans[index].id);}
        else {let _=root.remove_attribute("data-timeline-hold");}
    }
    if let Some(status)=web_sys::window().and_then(|window|window.document()).and_then(|document|document.get_element_by_id("timeline-pause-status")) {
        let text=hold.map_or_else(String::new,|index|format!("{:.1}s",(map.spans[index].output_end_ticks as f64/ticks-output).max(0.0)));
        if status.text_content().as_deref()!=Some(&text){status.set_text_content(Some(&text));}
    }
}
pub(crate) fn pause_readout_times(project_time:f64,duration:f64)->(f64,f64) {
    let Some(root)=root()else{return(project_time,duration);};
    let Some(map)=current_map()else{return(project_time,duration);};
    if map.spans.is_empty(){return(project_time,duration);}
    let matching=root.get_attribute("data-pause-project-time").and_then(|value|value.parse::<f64>().ok()).is_some_and(|time|(time-project_time).abs()<0.000_001);
    let current=if matching {root.get_attribute("data-pause-output-time").and_then(|value|value.parse().ok())}else{None}
        .unwrap_or_else(||map.output_at((project_time*f64::from(map.ticks_per_second)).round().max(0.0) as u64) as f64/f64::from(map.ticks_per_second));
    (current,map.output_duration_ticks as f64/f64::from(map.ticks_per_second))
}

/// Independent output clock. A hold freezes project time, never the transport's
/// elapsed output time. Explicit seeks and edited pause maps reset it once.
#[derive(Default)]
pub(crate) struct PausePreviewClock {map:Option<kelios_project::PauseMap>,output:f64,observed:f64,serial:u64}
impl PausePreviewClock {
    pub(crate) fn advance(&mut self,map:&kelios_project::PauseMap,requested:f64,serial:u64,elapsed:f64)->(f64,f64,Option<usize>) {
        if self.map.as_ref()!=Some(map)||requested!=self.observed||serial!=self.serial {
            self.output=map.output_at((requested*f64::from(map.ticks_per_second)).round().max(0.0) as u64) as f64/f64::from(map.ticks_per_second);
            self.map=Some(map.clone());self.serial=serial;
        }
        self.output=(self.output+elapsed.clamp(0.0,0.1)).min(map.output_duration_ticks as f64/f64::from(map.ticks_per_second));
        let sample=map.sample((self.output*f64::from(map.ticks_per_second)).round() as u64);
        let project=sample.project_ticks as f64/f64::from(map.ticks_per_second);self.observed=project;
        (project,self.output,sample.hold_index)
    }
}
