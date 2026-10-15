use super::*;

#[derive(Clone,Copy,PartialEq)]
struct Hsv {h:f64,s:f64,v:f64}
impl Hsv {
    fn from_rgb(rgb:u32)->Self {
        let r=f64::from((rgb>>16)&255)/255.0;
        let g=f64::from((rgb>>8)&255)/255.0;
        let b=f64::from(rgb&255)/255.0;
        let max=r.max(g).max(b);let min=r.min(g).min(b);let d=max-min;
        let h=if d==0.0 {0.0}else if max==r {((g-b)/d).rem_euclid(6.0)*60.0}else if max==g {((b-r)/d+2.0)*60.0}else{((r-g)/d+4.0)*60.0};
        Self {h,s:if max==0.0 {0.0}else{d/max},v:max}
    }
    fn rgb(self)->u32 {
        let c=self.v*self.s;let x=c*(1.0-((self.h/60.0).rem_euclid(2.0)-1.0).abs());let m=self.v-c;
        let (r,g,b)=match (self.h.rem_euclid(360.0)/60.0) as u8 {0=>(c,x,0.0),1=>(x,c,0.0),2=>(0.0,c,x),3=>(0.0,x,c),4=>(x,0.0,c),_=>(c,0.0,x)};
        let byte=|n:f64|((n+m)*255.0).round().clamp(0.0,255.0) as u32;
        (byte(r)<<16)|(byte(g)<<8)|byte(b)
    }
    fn at_point(self,x:f64,y:f64)->Self {
        // The wheel paints full-brightness colors. Selecting one must match
        // that paint, not inherit the previous canvas's near-black brightness.
        // Brightness can then darken the selected color explicitly.
        Self {h:(-y).atan2(x).to_degrees().rem_euclid(360.0),s:x.hypot(y).min(1.0),v:1.0}
    }
    fn reconcile(self,value:u32,saving:bool,interacting:bool)->Self {
        // Intermediate queued responses must not replace a newer local choice.
        // Keep hue/saturation when RGB already matches (notably black/white).
        if saving || interacting || self.rgb()==value {self}else{Self::from_rgb(value)}
    }
}
fn parse_hex(value:&str)->Option<u32> {
    let digits=value.trim().trim_start_matches('#');
    (digits.len()==6 && digits.bytes().all(|byte|byte.is_ascii_hexdigit())).then(||u32::from_str_radix(digits,16).ok()).flatten()
}
fn hex_preview(color:Hsv,text:&str)->Hsv {
    parse_hex(text).map(|rgb|color.reconcile(rgb,false,false)).unwrap_or(color)
}
fn pointer_color(id:&str,event:&PointerEvent,color:Hsv)->Option<Hsv> {
    let node=web_sys::window()?.document()?.get_element_by_id(id)?;
    let rect=node.get_bounding_client_rect();
    if rect.width()<=0.0 || rect.height()<=0.0 {return None;}
    let p=event.data().client_coordinates();
    Some(color.at_point((p.x-rect.left()-rect.width()/2.0)/(rect.width()/2.0),(p.y-rect.top()-rect.height()/2.0)/(rect.height()/2.0)))
}

/// Pointer drags edit a local swatch. Only release/keyboard/hex commits persist.
#[component]
pub(super) fn ColorWheel(value:u32,disabled:bool,saving:bool,oncommit:EventHandler<u32>)->Element {
    let id=use_signal(|| {
        static NEXT:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
        format!("canvas-color-wheel-{}",NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed))
    });
    let mut color=use_signal(||Hsv::from_rgb(value));
    let mut hex=use_signal(||format!("#{value:06X}"));
    let mut error=use_signal(String::new);
    let mut pointer=use_signal(||None::<i32>);
    let mut brightness_drag=use_signal(||false);
    use_effect(use_reactive!(|(value,disabled,saving)| {
        let interacting=pointer.peek().is_some() || *brightness_drag.peek();
        if !interacting && !disabled && !saving {
            let next=color.peek().reconcile(value,saving,interacting);
            color.set(next);hex.set(format!("#{value:06X}"));error.set(String::new());
        }
    }));
    let rgb=color().rgb();
    let radians=color().h.to_radians();
    let left=50.0+50.0*color().s*radians.cos();let top=50.0-50.0*color().s*radians.sin();
    rsx! {
        div {class:"canvas-color-picker",role:"group",aria_label:"Canvas background color",
            button {id:"{id}",r#type:"button",class:"canvas-color-wheel",disabled,
                aria_label:format!("Color wheel, #{rgb:06X}. Left and right change hue; up and down change saturation."),
                title:"Choose a color, then adjust brightness. Arrow keys adjust hue and saturation; Shift makes larger changes.",
                onpointerdown:move |event| {
                    if disabled || event.data().trigger_button()!=Some(dioxus::html::input_data::MouseButton::Primary) {return;}
                    event.prevent_default();event.stop_propagation();
                    if let Some(next)=pointer_color(&id(),&event,color()) {
                        color.set(next);hex.set(format!("#{:06X}",next.rgb()));error.set(String::new());pointer.set(Some(event.data().pointer_id()));
                        if let Some(node)=web_sys::window().and_then(|w|w.document()).and_then(|d|d.get_element_by_id(&id())) {
                            let _=node.set_pointer_capture(event.data().pointer_id());
                            if let Ok(node)=node.dyn_into::<web_sys::HtmlElement>() {let _=node.focus();}
                        }
                    }
                },
                onpointermove:move |event| {
                    if *pointer.peek()!=Some(event.data().pointer_id()) {return;}
                    if let Some(next)=pointer_color(&id(),&event,color()) {color.set(next);hex.set(format!("#{:06X}",next.rgb()));}
                },
                onpointerup:move |event| {
                    if *pointer.peek()!=Some(event.data().pointer_id()) {return;}
                    pointer.set(None);
                    if let Some(node)=web_sys::window().and_then(|w|w.document()).and_then(|d|d.get_element_by_id(&id())) {let _=node.release_pointer_capture(event.data().pointer_id());}
                    oncommit.call(color().rgb());
                },
                onpointercancel:move |_| {pointer.set(None);color.set(Hsv::from_rgb(value));hex.set(format!("#{value:06X}"));},
                onlostpointercapture:move |_| {if pointer.peek().is_some() {pointer.set(None);color.set(Hsv::from_rgb(value));hex.set(format!("#{value:06X}"));}},
                onkeydown:move |event| {
                    let mut next=color();let step=if event.modifiers().shift() {10.0}else{2.0};
                    match event.key() {
                        Key::ArrowLeft=>next.h=(next.h-step).rem_euclid(360.0),
                        Key::ArrowRight=>next.h=(next.h+step).rem_euclid(360.0),
                        Key::ArrowUp=>next.s=(next.s+step/100.0).min(1.0),
                        Key::ArrowDown=>next.s=(next.s-step/100.0).max(0.0),
                        Key::Escape=>{event.prevent_default();pointer.set(None);color.set(Hsv::from_rgb(value));hex.set(format!("#{value:06X}"));return;},
                        _=>return,
                    }
                    event.prevent_default();next.v=1.0;
                    color.set(next);hex.set(format!("#{:06X}",next.rgb()));oncommit.call(next.rgb());
                },
                span {class:"canvas-color-marker",style:format!("left:{left:.4}%;top:{top:.4}%;background:#{rgb:06X};"),aria_hidden:"true"}
            }
            label {class:"canvas-color-brightness",
                span {"Brightness" output {"{(color().v*100.0).round():.0}%"}}
                SettingsSlider {class:"canvas-color-brightness-slider",aria_label:"Background brightness",value:color().v*100.0,min:0.0,max:100.0,step:1.0,disabled,
                    oninput:move |value:f64| {brightness_drag.set(true);let mut next=color();next.v=value/100.0;color.set(next);hex.set(format!("#{:06X}",next.rgb()));},
                    oncommit:move |_| {brightness_drag.set(false);oncommit.call(color().rgb());},
                }
            }
            label {class:"canvas-color-hex-row",
                span {class:"canvas-color-swatch",style:format!("background:#{rgb:06X};"),aria_hidden:"true"}
                span {"Hex"}
                input {r#type:"text",class:"app-text-field",aria_label:"Background hex color",value:"{hex}",maxlength:"7",spellcheck:"false",disabled,
                    oninput:move |event| {
                        let text=event.value();
                        // Preview complete hex colors immediately, not only after blur.
                        // Partial/invalid input leaves the last valid swatch visible.
                        let next=hex_preview(color(),&text);
                        color.set(next);hex.set(text);error.set(String::new());
                    },
                    onkeydown:move |event| {if event.key()==Key::Enter {event.prevent_default();if let Some(node)=web_sys::window().and_then(|w|w.document()).and_then(|d|d.active_element()).and_then(|node|node.dyn_into::<web_sys::HtmlElement>().ok()) {let _=node.blur();}}},
                    onchange:move |_| {if let Some(rgb)=parse_hex(&hex()) {color.set(Hsv::from_rgb(rgb));hex.set(format!("#{rgb:06X}"));oncommit.call(rgb);}else{error.set("Use six color digits, for example #5279E8.".into());}},
                }
            }
            if !error().is_empty() {p {class:"editor-caption-form-error",role:"alert","{error}"}}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wheel_and_hex_round_trip_precise_colors() {
        for rgb in [0,0xffffff,0xff0000,0x00ff00,0x0000ff,0x5279e8,0x808080,0x12abef] {assert_eq!(Hsv::from_rgb(rgb).rgb(),rgb);}
        assert_eq!(parse_hex("#5279e8"),Some(0x5279e8));
        for bad in ["#123","#1234567","#hello!","", "#12345G"] {assert_eq!(parse_hex(bad),None);}
    }
    #[test]
    fn wheel_center_edges_and_outside_pointer_are_bounded() {
        let white=Hsv::from_rgb(0xffffff);
        assert_eq!(white.at_point(0.0,0.0).rgb(),0xffffff);
        assert_eq!(white.at_point(1.0,0.0).rgb(),0xff0000);
        assert_eq!(white.at_point(-1.0,0.0).rgb(),0x00ffff);
        assert_eq!(white.at_point(0.0,-1.0).rgb(),0x80ff00);
        assert_eq!(white.at_point(3.0,0.0).s,1.0);
        assert_eq!(Hsv::from_rgb(0).at_point(1.0,0.0).rgb(),0xff0000);
    }
    #[test]
    fn queued_saves_do_not_replace_newer_choices() {
        let chosen=Hsv::from_rgb(0x5279e8);
        // The first save may finish after another color was already selected.
        assert!(chosen.reconcile(0xff0000,true,false)==chosen);
        assert!(chosen.reconcile(0xff0000,false,true)==chosen);
        assert!(chosen.reconcile(0x5279e8,false,false)==chosen);
        // An authoritative failure rollback or Undo must still take effect at idle.
        assert_eq!(chosen.reconcile(0xff0000,false,false).rgb(),0xff0000);
    }
    #[test]
    fn save_acknowledgements_preserve_achromatic_marker_position() {
        for chosen in [Hsv {h:215.0,s:0.8,v:0.0},Hsv {h:215.0,s:0.0,v:1.0}] {
            assert!(chosen.reconcile(chosen.rgb(),false,false)==chosen);
        }
    }
    #[test]
    fn typed_hex_previews_without_blur_and_partial_input_keeps_last_color() {
        let original=Hsv::from_rgb(0x0c0e10);
        let red=hex_preview(original,"#FF0000");
        assert_eq!(red.rgb(),0xff0000);
        let blue=hex_preview(red,"5279e8");
        assert_eq!(blue.rgb(),0x5279e8);
        for partial in ["", "#", "#52", "#5279E", "#ZZZZZZ"] {
            assert!(hex_preview(blue,partial)==blue);
        }
    }
    #[test]
    fn selecting_displayed_wheel_colors_does_not_inherit_dark_canvas_brightness() {
        // The recording starts at #0C0E10: every click used to retain 6% value.
        for previous in [0x0c0e10,0x100e0a,0x050010,0x000000,0xffffff] {
            let color=Hsv::from_rgb(previous);
            assert_eq!(color.at_point(1.0,0.0).rgb(),0xff0000);
            assert_eq!(color.at_point(-1.0,0.0).rgb(),0x00ffff);
            assert_eq!(color.at_point(0.0,0.0).rgb(),0xffffff);
            assert_eq!(color.at_point(0.0,-1.0).v,1.0);
            let mut dimmed=color.at_point(1.0,0.0);
            dimmed.v=0.5;
            assert_eq!(dimmed.rgb(),0x800000);
        }
    }
}
