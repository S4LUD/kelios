//! Small view components keep dynamic choice loops out of the polling controller.
use super::*;
use kelios_project::{CameraFilter, CameraPicture};

#[component]
pub(super) fn CameraBackgroundChoices(selected:String,color:String,disabled:bool,onselect:EventHandler<&'static str>)->Element {
    rsx! {
        div {class:"camera-background-grid",
            for (kind,label) in [("none","No effect"),("blur","Blur"),("color","Color"),("image","Image")] {
                button {key:"{kind}",class:if selected==kind {"camera-background-choice active"}else{"camera-background-choice"},r#type:"button",aria_pressed:selected==kind,disabled,
                    title:if kind=="none" {"Show the original camera background"}else if kind=="image" {"Choose a background image. Cutout may miss fine details or fast motion."}else{"Replace or soften the background. Cutout may miss fine details or fast motion."},
                    onclick:move |_|onselect.call(kind),
                    span {class:"camera-bg-scene scene-{kind}",style:"--camera-sample-color:{color};",aria_hidden:"true",span {class:"camera-bg-person"}}
                    span {class:"camera-choice-label","{label}"
                        span {class:if selected==kind {"camera-choice-check selected"}else{"camera-choice-check"},aria_hidden:"true",Check {size:12,stroke_width:3}}
                    }
                }
            }
        }
    }
}

#[component]
pub(super) fn CameraFilterChoices(picture:CameraPicture,disabled:bool,onselect:EventHandler<CameraFilter>)->Element {
    rsx! {
        div {class:"camera-filter-grid",
            for (filter,label) in CameraFilter::ALL {
                button {key:"{label}",class:if picture.filter==filter {"camera-filter-choice active"}else{"camera-filter-choice"},r#type:"button",aria_pressed:picture.filter==filter,disabled,onclick:move |_|onselect.call(filter),
                    span {class:"camera-filter-swatch","data-look":filter_swatch(filter),aria_hidden:"true"}
                    span {"{label}"}
                    span {class:if picture.filter==filter {"camera-choice-check selected"}else{"camera-choice-check"},aria_hidden:"true",Check {size:12,stroke_width:3}}
                }
            }
        }
    }
}

#[component]
pub(super) fn CameraMirrorControl(enabled:bool,disabled:bool,ontoggle:EventHandler<()>)->Element {
    rsx! {
        div {class:"camera-mirror-row",span {id:"camera-mirror-label","Mirror camera"}
            button {class:if enabled {"camera-mirror-switch on"}else{"camera-mirror-switch"},r#type:"button",role:"switch",aria_labelledby:"camera-mirror-label",aria_checked:enabled,disabled,onclick:move |_|ontoggle.call(()),span {aria_hidden:"true"}}
        }
    }
}

fn filter_swatch(filter:CameraFilter)->&'static str {
    match filter {CameraFilter::Original=>"original",CameraFilter::Natural=>"natural",CameraFilter::Warm=>"warm",CameraFilter::Cool=>"cool",CameraFilter::Vivid=>"vivid",CameraFilter::Monochrome=>"monochrome"}
}
