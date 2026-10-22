use super::*;
use super::recording_controls::fit_recording_menu_to_content;
use kelios_project::CameraPicture;
use super::camera_appearance_views::{CameraBackgroundChoices, CameraFilterChoices, CameraMirrorControl};

pub(super) fn CameraControlsMenu() -> Element {
    rsx! { Stylesheets {} CameraAppearancePanel {onclose:move |_|close_camera_menu()} }
}

#[component]
pub(super) fn CameraAppearancePanel(
    #[props(default)] embedded: bool,
    onclose: EventHandler<()>,
) -> Element {
    let mut status = use_signal(StatusInfo::default);
    let mut tab = use_signal(|| "background");
    let busy = use_signal(|| false);
    let error = use_signal(String::new);
    let mut loaded = use_signal(|| false);
    let mut picture = use_signal(CameraPicture::default);
    let mut accepted = use_signal(CameraPicture::default);
    let mut saving = use_signal(|| false);
    let mut color = use_signal(|| "#4d4291".to_owned());
    let mut color_editing = use_signal(|| false);
    use_future(move || async move {
        if !embedded { super::overlays::set_transparent_document_background(); }
        loop {
            let poll_started_with = *accepted.peek();
            if let Ok(info) = serde_wasm_bindgen::from_value::<StatusInfo>(invoke("get_status", JsValue::UNDEFINED).await) {
                // A hidden recorder panel must reflect edits from the recording
                // toolbar, but never overwrite an unsaved edit or a newer ack.
                if !loaded() || picture_status_can_refresh(*picture.peek(), *accepted.peek(), saving(), poll_started_with) {
                    picture.set(info.camera_picture);
                    accepted.set(info.camera_picture);
                    loaded.set(true);
                }
                if !color_editing() { color.set(info.camera_background_color.clone()); }
                status.set(info);
            }
            sleep_ms(80).await;
        }
    });
    // Exactly one in-flight picture write. Coalesce slider input, never let an
    // older response replace a newer draft, and roll back only a failed draft.
    use_future(move || async move {
        let mut error = error;
        loop {
            sleep_ms(25).await;
            if !loaded() || *picture.peek() == *accepted.peek() { continue; }
            let submitted = *picture.peek();
            sleep_ms(75).await;
            if submitted != *picture.peek() { continue; }
            saving.set(true);
            let args = serde_wasm_bindgen::to_value(&serde_json::json!({"picture":submitted})).unwrap();
            let result = serde_wasm_bindgen::from_value::<Ack>(invoke("set_camera_picture", args).await);
            let success=result.as_ref().is_ok_and(|response|response.ok);
            let (saved,draft)=finish_picture_save(submitted,*picture.peek(),*accepted.peek(),success);
            accepted.set(saved);
            picture.set(draft);
            match result {
                Ok(response) if response.ok => error.set(String::new()),
                response => {
                    error.set(response.ok().and_then(|v|v.error).unwrap_or_else(|| "Could not save camera look. Try again.".into()));
                }
            }
            saving.set(false);
        }
    });
    // The panel has stable viewport-bounded geometry across all tabs. Fit the
    // floating host once, not again for tab/status/progress changes.
    use_effect(move || {
        if !embedded { spawn(fit_recording_menu_to_content()); }
    });
    let current = status.read().clone();
    rsx! {
        div { class:if embedded {"recorder-camera-appearance-shell"}else{"floating-recording-menu-shell"},
            div { id:"camera-appearance-panel",class:"floating-recording-menu camera-appearance-menu", "data-camera-appearance-layout":"cards-v2",role:"dialog", aria_label:"Camera appearance",
                onkeydown: move |event:KeyboardEvent| {if event.key()==Key::Escape {event.stop_propagation();onclose.call(());}},
                div {class:"camera-appearance-heading",
                    strong { title:"Changes apply to newly recorded camera footage, not screen video.", "Camera appearance" }
                    span {class:"camera-save-state",role:"status",aria_live:"polite",if saving()||picture()!=accepted(){"Saving…"}}
                    button {class:"camera-panel-close",r#type:"button",aria_label:"Close camera appearance",onclick:move |_|onclose.call(()), X {size:18}}
                }
                div {class:"camera-appearance-tabs", role:"group", aria_label:"Camera appearance section",
                    for (id,label) in [("background","Background"),("filters","Filters"),("enhance","Enhance"),("avatar","Avatar")] {
                        button {class:if tab()==id {"active"}else{""},r#type:"button",aria_pressed:tab()==id,onclick:move |_|tab.set(id),"{label}"}
                    }
                }
                div {class:"camera-appearance-content",
                    // Retain the component and its loaded snapshot while hidden.
                    // Switching back must not recreate the loading placeholder.
                    div {class:"camera-avatar-tab",hidden:tab()!="avatar",
                        super::camera_avatar::CameraAvatarControls {}
                    }
                    if tab()=="background" {
                        CameraBackgroundChoices {selected:current.camera_background.clone(),color:color(),disabled:busy()||!loaded(),onselect:move |kind:&'static str| {
                            let command=if kind=="image" {"choose_camera_background"}else{"set_camera_background"};
                            let args=if kind=="image" {JsValue::UNDEFINED}else{serde_wasm_bindgen::to_value(&CameraBackgroundArgs{kind:kind.into(),path:None,color:(kind=="color").then(||color())}).unwrap()};
                            run_camera_command(command,args,busy,error);
                        }
                        }
                        if current.camera_background=="color" {
                            label {class:"floating-camera-color", span {"Background color"}
                                input {r#type:"color",aria_label:"Camera background color",value:"{color}",disabled:busy(),
                                    onblur:move |_|color_editing.set(false),
                                    oninput:move |event| {color_editing.set(true);color.set(event.value());},
                                    onchange:move |event| {
                                        let args=serde_wasm_bindgen::to_value(&CameraBackgroundArgs{kind:"color".into(),path:None,color:Some(event.value())}).unwrap();
                                        spawn(async move {camera_command("set_camera_background",args,busy,error).await;color_editing.set(false);});
                                    }
                                }
                            }
                        }
                    } else if tab()=="filters" {
                        CameraFilterChoices {picture:picture(),disabled:!loaded(),onselect:move |filter|picture.write().filter=filter}
                    } else if tab()=="enhance" {
                        div {class:"camera-enhance-sliders",
                            for (property,label,min) in [("exposure","Exposure",-100),("brightness","Brightness",-100),("contrast","Contrast",-100),("saturation","Saturation",-100),("warmth","Warmth",-100),("sharpness","Sharpness",0)] {
                                label {class:"camera-enhance-control",span {"{label}" output {"{picture_value(picture(),property)}"}}
                                    SettingsSlider {class:"camera-picture-slider",aria_label:format!("Camera {label}"),value:f64::from(picture_value(picture(),property)),min:f64::from(min),max:100.0,step:1.0,disabled:!loaded(),
                                        oninput:move |value:f64|set_picture_value(picture,property,value as i16),oncommit:move |value:f64|set_picture_value(picture,property,value as i16)}
                                }
                            }
                        }
                    }
                }
                div {class:"camera-appearance-footer",hidden:tab()=="avatar",
                    super::camera_zoom::CameraZoomControl {}
                    CameraMirrorControl {enabled:current.camera_mirror,disabled:busy()||!loaded(),ontoggle:move |_| {
                            let args=serde_wasm_bindgen::to_value(&RecordingToggleArgs{enabled:!current.camera_mirror}).unwrap();
                            run_camera_command("set_camera_mirror",args,busy,error);
                    }}
                    if tab()!="background" {button {class:"camera-reset-look",r#type:"button",disabled:!loaded()||picture().neutral(),onclick:move |_|picture.set(CameraPicture::default()),RotateCcw {size:13},"Reset camera look"}}
                }
                if !error.read().is_empty() {p {class:"camera-panel-error",role:"alert","{error}"}}
            }
        }
    }
}

fn close_camera_menu() {
    spawn(async move {
        let args=serde_wasm_bindgen::to_value(&RecordingMenuArgs{menu:None,anchor_x:None}).unwrap();
        let _=invoke("set_recording_controls_menu",args).await;
    });
}
fn run_camera_command(command:&'static str,args:JsValue,busy:Signal<bool>,error:Signal<String>) {
    spawn(camera_command(command,args,busy,error));
}
async fn camera_command(command:&'static str,args:JsValue,mut busy:Signal<bool>,mut error:Signal<String>) {
    if busy() {return;}
    busy.set(true);
    match serde_wasm_bindgen::from_value::<Ack>(invoke(command,args).await) {
        Ok(response) if response.ok=>error.set(String::new()),
        result=>error.set(result.ok().and_then(|v|v.error).unwrap_or_else(||"Could not change camera appearance. Try again.".into())),
    }
    busy.set(false);
}
fn picture_value(picture:CameraPicture,property:&str)->i16 {
    match property {"exposure"=>picture.exposure,"brightness"=>picture.brightness,"contrast"=>picture.contrast,"saturation"=>picture.saturation,"warmth"=>picture.warmth,"sharpness"=>picture.sharpness,_=>0}
}
fn set_picture_value(mut picture:Signal<CameraPicture>,property:&str,value:i16) {
    let mut next=*picture.peek();
    match property {"exposure"=>next.exposure=value,"brightness"=>next.brightness=value,"contrast"=>next.contrast=value,"saturation"=>next.saturation=value,"warmth"=>next.warmth=value,"sharpness"=>next.sharpness=value,_=>return}
    if next.valid() {picture.set(next);}
}

fn finish_picture_save(submitted:CameraPicture,current:CameraPicture,saved:CameraPicture,success:bool)->(CameraPicture,CameraPicture) {
    if success {(submitted,current)}else{(saved,if current==submitted {saved}else{current})}
}

fn picture_status_can_refresh(draft:CameraPicture,accepted:CameraPicture,saving:bool,poll_started_with:CameraPicture)->bool {
    !saving && draft==accepted && accepted==poll_started_with
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_refresh_preserves_drafts_and_acknowledgements() {
        let original=CameraPicture::default();
        let changed=CameraPicture{brightness:30,..original};
        assert!(picture_status_can_refresh(original,original,false,original));
        assert!(!picture_status_can_refresh(changed,original,false,original));
        assert!(!picture_status_can_refresh(changed,changed,true,changed));
        assert!(!picture_status_can_refresh(changed,changed,false,original));
    }
    #[test]
    fn old_save_results_do_not_overwrite_a_new_edit_or_reset() {
        let original=CameraPicture::default();
        let first=CameraPicture{brightness:30,..original};
        let newer=CameraPicture{brightness:60,..original};
        assert_eq!(finish_picture_save(first,newer,original,true),(first,newer));
        assert_eq!(finish_picture_save(first,original,original,true),(first,original));
        assert_eq!(finish_picture_save(first,newer,original,false),(original,newer));
        assert_eq!(finish_picture_save(first,first,original,false),(original,original));
    }
    #[test]
    fn every_enhance_control_has_an_independent_readout() {
        let values=CameraPicture {exposure:1,brightness:2,contrast:3,saturation:4,warmth:5,sharpness:6,..Default::default()};
        for (i,property) in ["exposure","brightness","contrast","saturation","warmth","sharpness"].into_iter().enumerate(){assert_eq!(picture_value(values,property),i as i16+1);}
    }
}
