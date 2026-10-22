use super::*;
#[derive(Serialize)]
struct FeedbackArgs {
    category: String,
    message: String,
}
#[component]
pub(super) fn FeedbackSettings() -> Element {
    let mut message = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let mut error = use_signal(String::new);
    let mut sent = use_signal(|| false);
    rsx! {section{class:"settings-panel feedback-settings",
      div{class:"feedback-body",
        if sent(){p{class:"feedback-thanks",role:"status","Thanks! Your feedback was sent."}}
        if sent(){button{class:"feedback-secondary",onclick:move |_|{sent.set(false);error.set(String::new());},"Write another message"}}
        else{form{onsubmit:move|e|{e.prevent_default();async move{
          if busy(){return;}busy.set(true);error.set(String::new());
          let args=FeedbackArgs{category:"general".into(),message:message.read().trim().to_string()};
          if let Ok(args)=serde_wasm_bindgen::to_value(&args){
            match serde_wasm_bindgen::from_value::<Ack>(invoke("send_feedback",args).await){
              Ok(r) if r.ok=>{message.set(String::new());sent.set(true);},
              Ok(r)=>error.set(r.error.unwrap_or_else(||"Could not send feedback. Your message is still here.".into())),
              Err(_)=>error.set("Delivery couldn’t be confirmed. Your message is still here.".into()),
            }
          }else{error.set("Could not submit your message.".into());}busy.set(false);
        }},
          label{r#for:"feedback-message",class:"feedback-input-label","Your feedback"}
          textarea{id:"feedback-message",maxlength:1600,rows:4,required:true,disabled:busy(),placeholder:"What could we improve?",value:message(),oninput:move|e|message.set(e.value())}
          div{class:"feedback-footer",
            div{class:"feedback-actions",
              button{class:"feedback-send",r#type:"submit",disabled:busy() || message.read().trim().is_empty(),if busy(){"Sending…"}else{"Send"}}
            }
          }
        }}
        if !error.read().is_empty(){p{class:"feedback-error",role:"alert","{error}"}}
      }
    }}
}
