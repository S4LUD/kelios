use super::*;

#[component]
pub(crate) fn ElementControls(
    #[props(default = false)] sidebar: bool,
    clip: TimelineClip,
    selected_text: Option<String>,
    design: Option<kelios_project::ElementDesign>,
    fonts: Signal<Vec<String>>,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    text_busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
) -> Element {
    let mut error = error;
    let controls_saving = busy() || editor_commands::editor_edits_pending();
    let initial_text = design
        .as_ref()
        .and_then(|design| design.text.clone())
        .or(selected_text.clone())
        .unwrap_or_default();
    let initial_font = design
        .as_ref()
        .map(|design| design.font_family.clone())
        .unwrap_or_else(|| "Arial".into());
    let initial_text_size = design
        .as_ref()
        .map_or(100, |design| design.text_size_percent)
        .to_string();
    let mut text_size = use_signal(move || initial_text_size);
    let initial_style = design
        .as_ref()
        .map(|d| d.text_style.clone())
        .unwrap_or_default();
    let mut text_style = use_signal(move || initial_style);
    let mut font_family = use_signal(move || initial_font);
    let element_kind = design
        .as_ref()
        .map(|design| design.kind.clone())
        .unwrap_or_else(|| "text".into());
    let mut text_draft = use_signal(move || initial_text);
    let editable_text = selected_text.is_some() || design.is_some();
    use_effect(use_reactive!(|(design, selected_text)| {
        text_draft.set(
            design
                .as_ref()
                .and_then(|design| design.text.clone())
                .or(selected_text.clone())
                .unwrap_or_default(),
        );
        font_family.set(
            design
                .as_ref()
                .map(|design| design.font_family.clone())
                .unwrap_or_else(|| "Arial".into()),
        );
        text_size.set(
            design
                .as_ref()
                .map_or(100, |design| design.text_size_percent)
                .to_string(),
        );
        text_style.set(
            design
                .as_ref()
                .map(|d| d.text_style.clone())
                .unwrap_or_default(),
        );
    }));
    let previous_visual = clip.visual;
    let visual = element_editor::preview_visual(&clip.id, clip.visual);
    let clip_duration = clip.duration_ticks;
    if let Some(blur)=visual.region_blur {
        return rsx! {section {class:"editor-element-controls",
            InfoHeading {label:"Blur region controls",text:"Drag to move; use the corner handle or Width/Height to resize. Adjust its element-track edges for timing. This region stays fixed in the frame; it does not track moving subjects. Always review the exported video before sharing."}
            for (label,property,value,min,max,format) in [
                ("Horizontal","x",f64::from(visual.position_x_milli),-500.0,500.0,SliderValueFormat::PercentMilli),
                ("Vertical","y",f64::from(visual.position_y_milli),-500.0,500.0,SliderValueFormat::PercentMilli),
                ("Width","blur-width",f64::from(visual.scale_milli),1.0,1000.0,SliderValueFormat::PercentMilli),
                ("Height","blur-height",f64::from(blur.height_milli),1.0,1000.0,SliderValueFormat::PercentMilli),
                ("Blur strength (%)","blur-strength",f64::from(blur.strength_percent),1.0,100.0,SliderValueFormat::Integer),
            ] {
                SettingsValueSlider {label:label.to_owned(),aria_label:label.to_owned(),value,min,max,step:1.0,format,disabled:busy()||text_busy(),saving:controls_saving,live_value:true,
                    oninput:{let id=clip.id.clone();move |value:f64|{let next=element_slider_visual(element_editor::preview_visual(&id,visual),property,value);element_editor::set_visual_preview(&id,next,false);}},
                    oncommit:{let id=clip.id.clone();move |value:f64|{let next=element_slider_visual(element_editor::preview_visual(&id,visual),property,value);submit_element_visual_edit(id.clone(),clip_duration,previous_visual,next,EditorElementSignals{session,busy,error,can_undo,can_redo});}}
                }
            }
            p {class:"editor-panel-hint","Not secure redaction. Use an opaque cover for sensitive information."}
        }};
    }
    rsx! { section { class: "editor-element-controls",
        if editable_text {
            div { class: "editor-text-element-edit",
                label { if element_kind == "text" { "Text" } else { "Text inside shape (optional)" } }
                textarea {
                    maxlength: "80",
                    aria_label: "Edit text overlay",
                    id: format!("editor-{}-text-{}",if sidebar {"sidebar"}else{"element"},clip.id),
                    value: "{text_draft}",
                    oninput: move |event| text_draft.set(event.value()),
                }
                label { "Font",
                    SettingsSelect {aria_label:"Element font",selected:font_family,disabled:text_busy() || fonts.read().is_empty(),
                        unavailable_label:format!("{} (not installed)",font_family()),
                        options:fonts.read().iter().map(|font|(font.clone(),font.clone())).collect::<Vec<_>>()
                    }
                }
                if element_kind=="text" {
                    div {class:"text-settings-grid",
                        label {"Font size",input {r#type:"number",min:"8",max:"160",value:"{text_style().font_size}",onchange:move |e|{if let Ok(v)=e.value().parse(){let mut s=text_style();s.font_size=v;text_style.set(s);}}}}
                        label {"Weight",select {value:"{text_style().weight}",onchange:move |e|{if let Ok(v)=e.value().parse(){let mut s=text_style();s.weight=v;text_style.set(s);}},
                            for (v,l) in [(400,"Regular"),(500,"Medium"),(600,"Semibold"),(700,"Bold"),(800,"Extra bold")] {option {value:"{v}","{l}"}}
                        }}
                        label {"Line spacing (%)",input {r#type:"number",min:"80",max:"240",value:"{text_style().line_height_percent}",onchange:move |e|{if let Ok(v)=e.value().parse(){let mut s=text_style();s.line_height_percent=v;text_style.set(s);}}}}
                        label {"Letter spacing",input {r#type:"number",min:"-5",max:"30",value:"{text_style().letter_spacing}",onchange:move |e|{if let Ok(v)=e.value().parse(){let mut s=text_style();s.letter_spacing=v;text_style.set(s);}}}}
                    }
                    label {"Alignment",div {class:"text-settings-options",
                        for (value,label) in [("left","Left"),("center","Center"),("right","Right")] {
                            button {r#type:"button",class:if text_style().alignment==value {"active"}else{""},aria_pressed:text_style().alignment==value,
                                onclick:move |_|{let mut s=text_style();s.alignment=value.into();text_style.set(s);},"{label}"}
                        }
                    }}
                    label {"Vertical alignment",div {class:"text-settings-options",
                        for (value,label) in [("top","Top"),("middle","Middle"),("bottom","Bottom")] {
                            button {r#type:"button",class:if text_style().vertical_alignment==value {"active"}else{""},aria_pressed:text_style().vertical_alignment==value,
                                onclick:move |_|{let mut s=text_style();s.vertical_alignment=value.into();text_style.set(s);},"{label}"}
                        }
                    }}
                    div {class:"text-settings-grid",
                        label {"Color",input {r#type:"color",value:format!("#{:06x}",text_style().color_rgb),oninput:move |e|{if let Ok(v)=u32::from_str_radix(e.value().trim_start_matches('#'),16){let mut s=text_style();s.color_rgb=v;text_style.set(s);}}}}
                        label {"Style",
                            select {
                                aria_label:"Text style",
                                disabled:text_busy(),
                                value:if text_style().italic {"italic"}else{"normal"},
                                onchange:move |event| {
                                    let mut style=text_style();
                                    style.italic=event.value()=="italic";
                                    text_style.set(style);
                                },
                                option {value:"normal","Normal"}
                                option {value:"italic","Italic"}
                            }
                        }
                    }
                    label {"Text effect",div {class:"text-settings-options",
                        for (value,label) in [("none","None"),("outline","Outline"),("shadow","Shadow")] {
                            button {r#type:"button",class:if text_style().effect==value {"active"}else{""},aria_pressed:text_style().effect==value,
                                onclick:move |_|{let mut s=text_style();s.effect=value.into();text_style.set(s);},"{label}"}
                        }
                    }}
                }
                if element_kind != "text" {
                    div {class:"context-help-heading",span {"Text size (%)"} InfoHint {label:"Element text",text:"Changes text only; the shape size stays unchanged."}}
                    label {aria_label:"Text size (%)",
                        input {r#type:"number",min:"1",step:"5",aria_label:"Shape text size percent",value:"{text_size}",oninput:move |event|text_size.set(event.value())}
                    }
                }
                button {
                    class:"app-primary-action",
                    disabled: text_busy() || !text_style().is_valid() || (element_kind == "text" && text_draft().trim().is_empty()) || text_size().parse::<u16>().ok().is_none_or(|size|size==0),
                    onclick: {
                        let clip_id = clip.id.clone();
                        let kind = element_kind.clone();
                        move |_| {
                            // The dialog can change selection while native work
                            // runs. Keep the task in the window-owned scope.
                            let (text, font, size) = (text_draft(), font_family(), text_size().parse::<u16>().ok());
                            dioxus::dioxus_core::Runtime::current().in_scope(session.origin_scope(), || {
                                submit_editor_element_create(kind.clone(), 0, Some(text), Some(clip_id.clone()), Some(font), size, Some(text_style()),
                                    session, text_busy, error, can_undo, can_redo);
                            });
                        }
                    },
                    "Apply text settings"
                }
            }
        }
        label {class:"editor-element-size-input",
            span {"Size (%)"}
            input {r#type:"number",min:"0.1",step:"1",aria_label:"Element size percent",value:format!("{:.1}",f64::from(visual.scale_milli)/10.0),
                onchange:{let clip_id=clip.id.clone();move |event|{
                    match event.value().parse::<f64>() {
                        Ok(size) if size.is_finite() && size>=0.1 && size*10.0<=f64::from(u16::MAX)=>{
                            let mut next=visual;next.scale_milli=(size*10.0).round() as u16;
                            submit_element_visual_edit(clip_id.clone(),clip_duration,previous_visual,next,EditorElementSignals{session,busy,error,can_undo,can_redo});
                        }
                        _=>error.set("Enter a positive size within the project’s numeric range (up to 6553.5%).".into()),
                    }
                }}
            }
        }
        for (label, property, value, min, max, step) in [
            ("Horizontal", "x", visual.position_x_milli, -1000, 1000, 10),
            ("Vertical", "y", visual.position_y_milli, -1000, 1000, 10),
            ("Rotation", "rotation", visual.rotation_milli_degrees / 1000, -180, 180, 1),
            ("Opacity", "opacity", i32::from(visual.opacity_milli), 0, 1000, 10),
        ] {
            {
                let clip_id = clip.id.clone();
                let preview_id=clip.id.clone();
                rsx! {
                SettingsValueSlider { label:label.to_owned(),aria_label: label.to_owned(), min: min as f64, max: max as f64, step: step as f64, value: value as f64, disabled: busy() || text_busy(),saving:controls_saving,live_value:true,format:SliderValueFormat::Integer,
                    oninput:move |value:f64| {
                        let next=element_slider_visual(element_editor::preview_visual(&preview_id,visual),property,value);
                        element_editor::set_visual_preview(&preview_id,next,false);
                    },
                    oncommit: move |value: f64| {
                        let next=element_slider_visual(element_editor::preview_visual(&clip_id,visual),property,value);
                        submit_element_visual_edit(clip_id.clone(), clip_duration, previous_visual, next, EditorElementSignals { session, busy, error, can_undo, can_redo });
                    }
                }
            }
            }
        }
        p { class: "editor-library-section-label", "Entrance" }
        div { class: "editor-choice-grid",
            for (animation, label) in [(ElementAnimation::None, "None"), (ElementAnimation::Fade, "Fade"), (ElementAnimation::Scale, "Scale"), (ElementAnimation::SlideUp, "Slide up")] {
                {
                    let clip_id = clip.id.clone();
                    rsx! { button { class: if visual.entrance_animation == animation { "active" } else { "" }, onclick: move |_| { let mut next = visual; next.entrance_animation = animation; submit_element_visual_edit(clip_id.clone(), clip_duration, previous_visual, next, EditorElementSignals { session, busy, error, can_undo, can_redo }); }, "{label}" } }
                }
            }
        }
        p { class: "editor-library-section-label", "Exit" }
        div { class: "editor-choice-grid",
            for (animation, label) in [(ElementAnimation::None, "None"), (ElementAnimation::Fade, "Fade"), (ElementAnimation::Scale, "Scale"), (ElementAnimation::SlideUp, "Slide up")] {
                {
                    let clip_id = clip.id.clone();
                    rsx! { button { class: if visual.exit_animation == animation { "active" } else { "" }, onclick: move |_| { let mut next = visual; next.exit_animation = animation; submit_element_visual_edit(clip_id.clone(), clip_duration, previous_visual, next, EditorElementSignals { session, busy, error, can_undo, can_redo }); }, "{label}" } }
                }
            }
        }
            SettingsValueSlider {label:"Animation duration", aria_label: "Animation duration", min: 100.0, max: 1000.0, step: 50.0, value: (visual.animation_duration_ticks / 1000) as f64, disabled: busy() || text_busy(),saving:controls_saving,live_value:true,format:SliderValueFormat::Milliseconds,
                oninput: {let clip_id=clip.id.clone();move |value:f64|{let mut next=element_editor::preview_visual(&clip_id,visual);next.animation_duration_ticks=(value.round() as u64*1000).min(clip_duration);element_editor::set_visual_preview(&clip_id,next,false);}},
                oncommit: { let clip_id = clip.id.clone(); move |value: f64| { let mut next = element_editor::preview_visual(&clip_id,visual); next.animation_duration_ticks = value.round() as u64 * 1000; submit_element_visual_edit(clip_id.clone(), clip_duration, previous_visual, next, EditorElementSignals { session, busy, error, can_undo, can_redo }); } }
            }
    } }
}

struct EditorElementSignals {
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
}

pub(super) fn element_slider_visual(
    mut visual: VisualAdjustment,
    property: &str,
    value: f64,
) -> VisualAdjustment {
    let value = value.round() as i32;
    match property {
        "blur-width" => visual.scale_milli=value.clamp(1,1000) as u16,
        "blur-height" => {if let Some(blur)=visual.region_blur.as_mut(){blur.height_milli=value.clamp(1,1000) as u16;}},
        "blur-strength" => {if let Some(blur)=visual.region_blur.as_mut(){blur.strength_percent=value.clamp(1,100) as u8;}},
        "x" => visual.position_x_milli = value,
        "y" => visual.position_y_milli = value,
        "scale" => visual.scale_milli = value as u16,
        "rotation" => visual.rotation_milli_degrees = value * 1000,
        _ => visual.opacity_milli = value as u16,
    }
    visual.constrain_blur_position();
    visual
}

#[cfg(test)]
mod region_blur_controls_tests {
    use super::*;
    #[test]
    fn blur_sliders_preserve_other_fields_and_keep_the_region_inside_the_frame() {
        let initial=VisualAdjustment{scale_milli:300,region_blur:Some(kelios_project::RegionBlur{height_milli:200,strength_percent:60}),..Default::default()};
        let wide=element_slider_visual(initial,"blur-width",700.0);
        assert_eq!(wide.scale_milli,700);assert_eq!(wide.region_blur,initial.region_blur);
        let tall=element_slider_visual(wide,"blur-height",800.0);
        assert_eq!(tall.region_blur.unwrap().height_milli,800);
        let strong=element_slider_visual(tall,"blur-strength",90.0);
        assert_eq!(strong.region_blur.unwrap().strength_percent,90);
        let moved=element_slider_visual(strong,"x",500.0);
        assert_eq!(moved.position_x_milli,150);
        assert_eq!(moved.blur_rect_milli(),Some([300,100,700,800]));
        let patch=kelios_project::ElementVisualPatch::between(initial,strong);
        assert_eq!(patch.region_blur,strong.region_blur);
        assert_eq!(patch.scale_milli,Some(700));
        assert_eq!(patch.opacity_milli,None);
    }
}

fn submit_element_visual_edit(
    clip_id: String,
    clip_duration: u64,
    previous: kelios_project::VisualAdjustment,
    mut next: kelios_project::VisualAdjustment,
    signals: EditorElementSignals,
) {
    let EditorElementSignals {
        session,
        busy,
        error,
        can_undo,
        can_redo,
    } = signals;
    next.animation_duration_ticks = next.animation_duration_ticks.min(clip_duration);
    element_editor::set_visual_preview(&clip_id, next, true);
    submit_editor_edit(
        EditOperation::PatchElementVisual {
            clip_id,
            patch: kelios_project::ElementVisualPatch::between(previous, next),
        },
        session,
        busy,
        error,
        can_undo,
        can_redo,
    );
}
