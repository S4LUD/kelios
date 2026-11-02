use super::*;

#[derive(Clone, Default, Deserialize)]
pub(super) struct Status {
    #[serde(default)]
    pub(super) profiles: Vec<Profile>,
    #[serde(default)]
    pub(super) active_profile: Option<String>,
    #[serde(default)]
    pub(super) has_key: bool,
    #[serde(default)]
    pub(super) model: String,
}
#[derive(Clone, Default, PartialEq, Deserialize)]
pub(super) struct Profile {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) model: String,
    pub(super) config: ApiConfig,
}
#[derive(Clone, Deserialize, Serialize, PartialEq)]
pub(super) struct ApiConfig {
    pub(super) protocol: String,
    pub(super) endpoint: String,
    pub(super) context_tokens: u64,
    pub(super) output_tokens: u64,
    #[serde(default="default_thinking")]
    pub(super) thinking: String,
}
fn default_thinking()->String {"default".into()}
impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            protocol: "compatible".into(),
            endpoint: String::new(),
            context_tokens: 32768,
            output_tokens: 4096,
            thinking: default_thinking(),
        }
    }
}

fn displayed_api_format(protocol: &str) -> String {
    if protocol == "anthropic" {"anthropic"} else {"open_ai"}.into()
}

fn token_input(context:&str,output:&str)->Result<(u64,u64),&'static str> {
    const MAX_SAFE_INTEGER:u64=9_007_199_254_740_991;
    let context=context.trim().parse::<u64>().map_err(|_|"Context tokens must be a whole number.")?;
    let output=output.trim().parse::<u64>().map_err(|_|"Output tokens must be a whole number.")?;
    if !(4096..=MAX_SAFE_INTEGER).contains(&context){return Err("Context tokens must be at least 4,096 and within the supported integer range.");}
    if !(128..=MAX_SAFE_INTEGER).contains(&output){return Err("Output tokens must be at least 128 and within the supported integer range.");}
    if output>=context{return Err("Output tokens must be smaller than context tokens to leave room for input.");}
    Ok((context,output))
}

fn saved_api_format(selected: &str, endpoint: &str, original: &ApiConfig) -> String {
    // Existing formats stay readable without moving credentials or silently
    // changing their request contract merely by opening/editing the dialog.
    if selected == displayed_api_format(&original.protocol) && endpoint == original.endpoint {
        return original.protocol.clone();
    }
    if selected == "anthropic" {return "anthropic".into();}
    if endpoint == "https://api.openai.com/v1/chat/completions" {"open_ai"} else {"compatible"}.into()
}

#[cfg(test)]
mod api_format_tests {
    use super::*;
    #[test]
    fn two_displayed_formats_preserve_existing_profile_contracts() {
        for protocol in ["open_ai", "compatible", "open_router"] {
            let original=ApiConfig {protocol:protocol.into(),endpoint:"https://provider.example/v1/chat/completions".into(),..Default::default()};
            assert_eq!(displayed_api_format(protocol),"open_ai");
            assert_eq!(saved_api_format("open_ai",&original.endpoint,&original),protocol);
        }
        assert_eq!(displayed_api_format("anthropic"),"anthropic");
    }
    #[test]
    fn new_openai_choice_supports_official_and_custom_endpoints() {
        let original=ApiConfig::default();
        assert_eq!(saved_api_format("open_ai","https://api.openai.com/v1/chat/completions",&original),"open_ai");
        assert_eq!(saved_api_format("open_ai","https://provider.example/chat/completions",&original),"compatible");
        assert_eq!(saved_api_format("anthropic","https://provider.example/messages",&original),"anthropic");
    }
}
pub(super) async fn call<T: serde::de::DeserializeOwned>(
    name: &str,
    args: serde_json::Value,
) -> Result<T, String> {
    let args = serde_wasm_bindgen::to_value(&args)
        .map_err(|_| "Could not prepare connection settings.".to_owned())?;
    let response: serde_json::Value = serde_wasm_bindgen::from_value(invoke(name, args).await)
        .map_err(|_| "Unexpected connection response.".to_owned())?;
    if response["ok"]==true {
        // Explicit null is a valid result for () and Option<T>; a missing
        // data field remains a protocol error.
        let data=response.get("data").ok_or("The action returned no result.")?;
        serde_json::from_value(data.clone()).map_err(|_|"Unexpected action response.".into())
    } else {
        Err(response["error"].as_str().unwrap_or("The action failed.").to_owned())
    }
}

#[component]
pub(super) fn AiConnectionSetup(active: bool) -> Element {
    let mut status = use_signal(Status::default);
    let mut loading = use_signal(|| true);
    let mut error = use_signal(String::new);
    let mut editing = use_signal(|| None::<Profile>);
    let mut deleting = use_signal(|| None::<Profile>);
    let reload = use_callback(move |()| {
        spawn(async move {
            loading.set(true);
            match call::<Status>("get_ai_connection", serde_json::json!({})).await {
                Ok(s) => status.set(s),
                Err(e) => error.set(e),
            }
            loading.set(false);
        });
    });
    use_future(move || async move {
        match call::<Status>("get_ai_connection", serde_json::json!({})).await {
            Ok(s) => status.set(s),
            Err(e) => error.set(e),
        }
        loading.set(false);
    });
    use_effect(use_reactive!(|(active,)| {
        if !active {
            editing.set(None);
            deleting.set(None);
        }
    }));
    rsx! {
        section {class:"editor-ai-model-list",aria_label:"AI model settings",
            header {h2 {"Models"}button {class:"editor-ai-secondary",disabled:loading()||status.read().profiles.len()>=32,onclick:move |_|{error.set(String::new());deleting.set(None);editing.set(Some(Profile::default()));},Plus {size:15,stroke_width:2} "Add model"}}
            if loading(){p {class:"editor-ai-help",role:"status","Loading…"}}
            else if status.read().profiles.is_empty(){p {class:"editor-ai-help","Add a model to start chatting."}}
            for profile in status.read().profiles.iter(){
                article {class:"editor-ai-model-row",key:"{profile.id}",
                    div {class:"editor-ai-model-copy",strong {"{profile.name}"}if profile.name!=profile.model {span {"{profile.model}"}}}
                    button {class:"editor-ai-model-action",title:"Edit {profile.name}",aria_label:"Edit {profile.name}",disabled:loading(),onclick:{let profile=profile.clone();move |_|{error.set(String::new());deleting.set(None);editing.set(Some(profile.clone()));}},Pencil {size:16,stroke_width:2}}
                    button {class:"editor-ai-model-action",title:"Delete {profile.name}",aria_label:"Delete {profile.name}",disabled:loading(),onclick:{let profile=profile.clone();move |_|{error.set(String::new());editing.set(None);deleting.set(Some(profile.clone()));}},Trash {size:16,stroke_width:2}}
                }
            }
            if !error.read().is_empty(){p {class:"editor-ai-setup-error",role:"alert","{error}"}}
        }
        if let Some(profile)=editing(){AiModelEditor {seed:profile,
            on_saved:move |value:Status|{status.set(value);editing.set(None);},
            on_close:move |_|{editing.set(None);reload.call(());}
        }}
        if let Some(profile)=deleting(){AiModelDelete {profile,
            on_deleted:move |value:Status|{status.set(value);deleting.set(None);},
            on_close:move |_|{deleting.set(None);}
        }}
    }
}

#[component]
fn AiModelDialog(
    title: String,
    busy: bool,
    #[props(default)] close_on_outside: bool,
    on_close: EventHandler<()>,
    children: Element,
) -> Element {
    let mut evaluator = use_signal(|| None::<document::Eval>);
    use_future(move || async move {
        next_animation_frame().await;
        let mut current = document::eval(include_str!("../../../../assets/ai-model-dialog.js"));
        evaluator.set(Some(current));
        while let Ok(event) = current.recv::<String>().await {
            if event == "close" {
                on_close.call(());
            }
        }
    });
    use_effect(move || {
        if let Some(current) = evaluator() {
            let _ =
                current.send(serde_json::json!({"blocked":busy,"closeOnOutside":close_on_outside}));
        }
    });
    use_drop(move || {
        if let Some(current) = *evaluator.peek() {
            let _ = current.send(serde_json::json!({"stop":true}));
        }
    });
    rsx! {dialog {id:"ai-model-dialog",class:"ai-model-dialog",aria_label:"{title}",
        header {h2 {"{title}"}button {class:"editor-ai-model-action",title:"Close",aria_label:"Close model dialog",disabled:busy,onclick:move |_|on_close.call(()),X {size:18,stroke_width:2}}}
        {children}
    }}
}

#[component]
fn AiModelEditor(
    seed: Profile,
    on_saved: EventHandler<Status>,
    on_close: EventHandler<()>,
) -> Element {
    let new = seed.id.is_empty();
    let profile_id = use_signal(|| seed.id.clone());
    let mut name = use_signal(|| seed.name.clone());
    let mut model = use_signal(|| seed.model.clone());
    let protocol = use_signal(|| displayed_api_format(&seed.config.protocol));
    let original_config = use_signal(|| seed.config.clone());
    let thinking = use_signal(|| seed.config.thinking.clone());
    let mut endpoint = use_signal(|| seed.config.endpoint.clone());
    let mut context = use_signal(|| seed.config.context_tokens.to_string());
    let mut output = use_signal(|| seed.config.output_tokens.to_string());
    let mut key = use_signal(String::new);
    let mut error = use_signal(String::new);
    let mut saving = use_signal(|| false);
    let disposed = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(false)));
    let drop_disposed = disposed.clone();
    use_drop(move || {
        drop_disposed.set(true);
    });
    let close_disposed = disposed.clone();
    let close = use_callback(move |()| {
        if !saving() {
            close_disposed.set(true);
            key.set(String::new());
            on_close.call(());
        }
    });
    let submit = move |_| {
        if saving() {
            return;
        }
        let (context_tokens,output_tokens)=match token_input(&context.peek(),&output.peek()) {
            Ok(limits)=>limits,Err(message)=>{error.set(message.into());return;}
        };
        saving.set(true);
        error.set(String::new());
        let typed_key = key.peek().clone();
        key.set(String::new());
        let wire_protocol = saved_api_format(&protocol.peek(),endpoint.peek().trim(),&original_config.peek());
        let args = serde_json::json!({"name":name.peek().trim(),"model":model.peek().trim(),"profileId":if profile_id.peek().is_empty(){None}else{Some(profile_id.peek().clone())},"config":{"protocol":wire_protocol,"endpoint":endpoint.peek().trim(),"context_tokens":context_tokens,"output_tokens":output_tokens,"thinking":thinking.peek().clone()},"apiKey":if typed_key.is_empty(){None}else{Some(typed_key)},"routingPolicy":"standard","acceptStandardRouting":true});
        let disposed = disposed.clone();
        // Saving is local. Provider validation happens when sending a message.
        wasm_bindgen_futures::spawn_local(async move {
            let response = call::<Status>("save_ai_connection", args).await;
            if disposed.get() {
                return;
            }
            let saved = match response {
                Ok(s) => s,
                Err(e) => {
                    error.set(e);
                    saving.set(false);
                    return;
                }
            };
            saving.set(false);
            on_saved.call(saved);
        });
    };
    rsx! {AiModelDialog {title:if new{"Add model".to_owned()}else{"Edit model".to_owned()},busy:saving(),on_close:move |_|close.call(()),
        section {class:"ai-model-fields",
            label {r#for:"ai-profile-name","Name"}input {id:"ai-profile-name",value:"{name}",autofocus:true,maxlength:"80",disabled:saving(),oninput:move |e|name.set(e.value())}
            span {class:"editor-ai-field-label","API format"}
            SettingsSelect {aria_label:"API format".to_owned(),selected:protocol,disabled:saving(),options:vec![("open_ai".into(),"OpenAI".into()),("anthropic".into(),"Claude".into())],on_change:move |_|endpoint.set(if protocol.peek().as_str()=="anthropic"{"https://api.anthropic.com/v1/messages"}else{"https://api.openai.com/v1/chat/completions"}.into())}
            label {r#for:"ai-endpoint","API endpoint"}input {id:"ai-endpoint",r#type:"url",value:"{endpoint}",placeholder:"https://your-provider/v1/chat/completions",maxlength:"512",autocomplete:"off",spellcheck:"false",disabled:saving(),oninput:move |e|endpoint.set(e.value())}
            label {r#for:"ai-model-id","Model ID"}input {id:"ai-model-id",value:"{model}",maxlength:"256",autocomplete:"off",spellcheck:"false",disabled:saving(),oninput:move |e|model.set(e.value())}
            label {r#for:"ai-api-key","API key"}input {id:"ai-api-key",r#type:"password",value:"{key}",placeholder:if profile_id().is_empty(){"Paste your key"}else{"Leave blank to keep your key"},maxlength:"512",autocomplete:"new-password",disabled:saving(),oninput:move |e|key.set(e.value())}
            span {class:"editor-ai-field-label","Thinking"}
            SettingsSelect {aria_label:"Thinking level".to_owned(),selected:thinking,disabled:saving(),options:vec![("default".into(),"Default".into()),("off".into(),"Off".into()),("low".into(),"Light".into()),("medium".into(),"Medium".into()),("high".into(),"High".into())],on_change:move |_|{}}
            if endpoint().starts_with("https://api.xiaomimimo.com/")&&model().starts_with("mimo-v2.") {p {class:"editor-ai-help","MiMo supports On/Off. Light, Medium and High use the same thinking mode."}}
            details {class:"ai-model-limits",summary {"Request limits"},div {class:"editor-ai-transcript-range",
                label {"Context tokens" input {r#type:"number",min:"4096",max:"9007199254740991",step:"1",value:"{context}",disabled:saving(),oninput:move |e|context.set(e.value())}}
                label {"Output tokens" input {r#type:"number",min:"128",max:"9007199254740991",step:"1",value:"{output}",disabled:saving(),oninput:move |e|output.set(e.value())}}
            }}
        }
        if !error.read().is_empty(){p {class:"editor-ai-setup-error",role:"alert","{error}"}}
        footer {button {class:"editor-ai-secondary",disabled:saving(),onclick:move |_|close.call(()),"Cancel"}button {class:"editor-tool-import",disabled:saving()||name.read().trim().is_empty()||model.read().trim().is_empty()||endpoint.read().trim().is_empty()||(profile_id().is_empty()&&key.read().is_empty()),onclick:submit,if saving(){"Saving…"}else{"Save"}}}
    }}
}

#[component]
fn AiModelDelete(
    profile: Profile,
    on_deleted: EventHandler<Status>,
    on_close: EventHandler<()>,
) -> Element {
    let mut deleting = use_signal(|| false);
    let mut error = use_signal(String::new);
    let close = use_callback(move |()| {
        if !deleting() {
            on_close.call(());
        }
    });
    let delete_id = profile.id.clone();
    let remove = move |_| {
        let id = delete_id.clone();
        async move {
            if deleting() {
                return;
            }
            deleting.set(true);
            error.set(String::new());
            match call::<Status>(
                "update_ai_profile_selection",
                serde_json::json!({"profileId":id,"remove":true}),
            )
            .await
            {
                Ok(s) => on_deleted.call(s),
                Err(e) => {
                    error.set(e);
                    deleting.set(false);
                }
            }
        }
    };
    rsx! {AiModelDialog {title:"Delete model?".to_owned(),busy:deleting(),close_on_outside:true,on_close:move |_|close.call(()),
        p {"Delete {profile.name} and its stored API key?"}
        if !error.read().is_empty(){p {class:"editor-ai-setup-error",role:"alert","{error}"}}
        footer {button {class:"editor-ai-secondary",disabled:deleting(),onclick:move |_|close.call(()),"Cancel"}button {class:"editor-tool-import ai-model-delete",disabled:deleting(),onclick:remove,if deleting(){"Deleting…"}else{"Delete"}}}
    }}
}
