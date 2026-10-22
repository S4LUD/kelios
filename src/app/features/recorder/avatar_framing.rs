use super::*;
#[derive(Deserialize)]struct Framing {zoom_percent:u16,vertical_percent:i16}
#[derive(Deserialize)]struct FramingReply {ok:bool,data:Option<Framing>}
#[component]
pub(super) fn AvatarFramingControls(disabled:bool)->Element{
    let mut draft=use_signal(||(100u16,0i16));
    let mut accepted=use_signal(||(100u16,0i16));
    let mut loaded=use_signal(||false);
    let mut saving=use_signal(||false);
    let mut error=use_signal(String::new);
    let mut view=use_signal(||"body".to_owned());
    let mut position_open=use_signal(||false);
    use_effect(move||{let current=draft();let next=match current{(100,0)=>"body",(160,0)=>"shoulders",(225,0)=>"face",_=>"custom"};if view.peek().as_str()!=next{view.set(next.into());}});
    use_future(move||async move{loop{
        let started=*accepted.peek();
        if let Ok(reply)=serde_wasm_bindgen::from_value::<FramingReply>(invoke("get_camera_avatar_state",JsValue::UNDEFINED).await){
            if reply.ok {if let Some(next)=reply.data {
                if (100..=300).contains(&next.zoom_percent)&&(-100..=100).contains(&next.vertical_percent)&&(!loaded()||(!saving()&&*draft.peek()==*accepted.peek()&&started==*accepted.peek())){let next=(next.zoom_percent,next.vertical_percent);draft.set(next);accepted.set(next);loaded.set(true);}
            }}
        }
        sleep_ms(500).await;
    }});
    use_future(move||async move{loop{
        sleep_ms(25).await;
        if !loaded()||*draft.peek()==*accepted.peek(){continue;}
        let submitted=*draft.peek();sleep_ms(60).await;if submitted!=*draft.peek(){continue;}
        saving.set(true);
        let args=serde_wasm_bindgen::to_value(&serde_json::json!({"zoom":submitted.0,"vertical":submitted.1})).unwrap();
        let result=serde_wasm_bindgen::from_value::<Ack>(invoke("set_camera_avatar_framing",args).await);
        let success=result.as_ref().is_ok_and(|r|r.ok);
        let (saved,next)=finish_save(submitted,*draft.peek(),*accepted.peek(),success);accepted.set(saved);draft.set(next);
        error.set(if success{String::new()}else{result.ok().and_then(|r|r.error).unwrap_or_else(||"Could not save avatar framing. Try again.".into())});saving.set(false);
    }});
    let current=draft();let zoom=format!("{:.2}×",f64::from(current.0)/100.0);let inactive=disabled||!loaded();
    rsx!{div {class:"avatar-framing-controls",
        div {class:"camera-avatar-art-heading",span {"View"} InfoHint {label:"Avatar framing",text:"Choose a view, then fine-tune avatar zoom. Position adjusts vertical framing. These controls do not zoom the webcam or change tracking input. The selected camera shape still clips the outer edge."}}
        SettingsSelect {aria_label:"Avatar view",selected:view,disabled:inactive,
            options:vec![("body".into(),"Upper body".into()),("shoulders".into(),"Face & shoulders".into()),("face".into(),"Face".into()),("custom".into(),"Custom".into())],
            on_change:move|choice:String|{match choice.as_str(){"body"=>draft.set((100,0)),"shoulders"=>draft.set((160,0)),"face"=>draft.set((225,0)),_=>{}}}
        }
        label {class:"camera-enhance-control",span {"Avatar zoom" output {"{zoom}"}}
            SettingsSlider {class:"avatar-zoom-slider",aria_label:"Avatar zoom",value:f64::from(current.0),min:100.0,max:300.0,step:5.0,disabled:inactive,oninput:move|v:f64|draft.write().0=(v as u16).clamp(100,300),oncommit:move|v:f64|draft.write().0=(v as u16).clamp(100,300)}
        }
        button {class:"avatar-position-toggle",r#type:"button",aria_expanded:position_open(),onclick:move |_|position_open.toggle(),span {"Position"} ChevronDown {size:14}}
        div {hidden:!position_open(),class:"avatar-position-controls",
        label {class:"camera-enhance-control",span {"Vertical position" output {"{current.1}%"}}
            SettingsSlider {class:"avatar-vertical-slider",aria_label:"Avatar vertical position",value:f64::from(current.1),min:-100.0,max:100.0,step:1.0,disabled:inactive,oninput:move|v:f64|draft.write().1=(v as i16).clamp(-100,100),oncommit:move|v:f64|draft.write().1=(v as i16).clamp(-100,100)}
        }
        }
        if !error().is_empty(){p {class:"camera-panel-error",role:"alert","{error}"}}
    }}
}
fn finish_save<T:Copy+PartialEq>(submitted:T,draft:T,saved:T,success:bool)->(T,T){if success{(submitted,draft)}else{(saved,if draft==submitted{saved}else{draft})}}
#[cfg(test)]mod tests{use super::*;#[test]fn pending_framing_edits_survive_old_responses(){assert_eq!(finish_save((160,0),(225,15),(100,0),true),((160,0),(225,15)));assert_eq!(finish_save((160,0),(225,15),(100,0),false),((100,0),(225,15)));assert_eq!(finish_save((160,0),(160,0),(100,0),false),((100,0),(100,0)));}}
