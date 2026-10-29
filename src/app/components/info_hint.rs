use super::*;
use lucide_dioxus::Info;

/// Keep the icon attached to the short label it explains, never on a spare row.
#[component]
pub(super) fn InfoHeading(label:String,text:String)->Element {
    rsx! {div {class:"context-help-heading",
        span {class:"context-help-label","{label}"}
        InfoHint {label,text}
    }}
}

/// Shared top-layer tooltip. It never adds a row or changes panel height.
#[component]
pub(super) fn InfoHint(label:String,text:String)->Element {
    let id=use_hook(||{
        static NEXT:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
        format!("kelios-help-{}",NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed))
    });
    let click_id=id.clone();let cleanup_id=id.clone();
    use_drop(move||{
        let id=serde_json::to_string(&cleanup_id).unwrap();
        let _=document::eval(&format!("window.__keliosInfoTooltips?.get({id})?.();"));
    });
    rsx! {
        span {class:"context-help",
            onpointerdown:move |event|event.stop_propagation(),
            onclick:move |event|event.stop_propagation(),
            onkeydown:move |event|{if event.key()!=Key::Escape {event.stop_propagation();}},
            button {id:format!("{id}-button"),class:"context-help-toggle",r#type:"button",aria_label:"About {label}",aria_controls:id.clone(),aria_expanded:"false",
                onclick:move |event|{
                    event.stop_propagation();
                    let encoded=serde_json::to_string(&click_id).unwrap();
                    let _=document::eval(&format!("({})({encoded});",include_str!("../../../assets/context-help.js")));
                },
                span {aria_hidden:"true",Info {size:15}}
            }
            span {id,class:"context-help-tooltip",role:"tooltip","popover":"auto","{text}"}
        }
    }
}
