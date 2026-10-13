use super::*;

#[derive(Clone,Copy)]
pub(super) struct AudioDeviceRefresh { requested:Signal<u64> }
impl AudioDeviceRefresh {
    pub fn request(mut self) {
        let next=self.requested.try_peek().ok().map(|current|current.wrapping_add(1));
        if let Some(next)=next {self.requested.set(next);}
    }
}
#[derive(Deserialize)]
struct DeviceReply {ok:bool,data:Option<AudioDeviceLists>}
fn successful_inventory(raw:JsValue)->Option<AudioDeviceLists> {
    let reply:DeviceReply=serde_wasm_bindgen::from_value(raw).ok()?;
    device_reply_inventory(reply)
}
fn device_reply_inventory(reply:DeviceReply)->Option<AudioDeviceLists> {
    let devices=reply.ok.then_some(reply.data).flatten()?;
    for direction in [&devices.inputs,&devices.outputs] {
        let mut ids=std::collections::HashSet::new();
        if direction.iter().any(|device|device.id.is_empty()||device.name.is_empty()||!ids.insert(&device.id)){return None;}
    }
    Some(devices)
}
/// One serial refresh loop per owning window. Polling catches hot-plug,
/// Bluetooth reconnects and device renames, even while a picker stays open.
/// Opening a picker wakes the loop early; no overlapping stale replies.
pub(super) fn use_audio_device_refresh(mut inputs:Signal<Vec<AudioDevice>>,mut outputs:Signal<Vec<AudioDevice>>)->AudioDeviceRefresh {
    let requested=use_signal(||0u64);
    use_future(move||async move {
        loop {
            let observed=*requested.peek();
            if let Some(devices)=successful_inventory(invoke("list_audio_devices",JsValue::UNDEFINED).await) {
                if *inputs.peek()!=devices.inputs {inputs.set(devices.inputs);}
                if *outputs.peek()!=devices.outputs {outputs.set(devices.outputs);}
            }
            for _ in 0..20 {
                sleep_ms(100).await;
                if *requested.peek()!=observed {break;}
            }
        }
    });
    AudioDeviceRefresh {requested}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_identity_and_names_participate_in_inventory_changes() {
        let first=AudioDevice {id:"stable-id".into(),name:"Microphone".into()};
        let mut changed=first.clone();assert!(first==changed);
        changed.name="Renamed microphone".into();assert!(first!=changed);
        changed=first.clone();changed.id="reconnected-id".into();assert!(first!=changed);
    }
    #[test]
    fn refresh_never_writes_selected_preferences_or_capture_controls() {
        let source=include_str!("audio_device_refresh.rs").split("#[cfg(test)]").next().unwrap();
        assert!(!source.contains("mic_device.set"));assert!(!source.contains("system_device.set"));
        assert!(!source.contains("configure_mic_meter"));assert!(!source.contains("set_recording_"));
        assert!(source.contains("if *inputs.peek()!=devices.inputs"));
    }
    #[test]
    fn failures_and_malformed_replies_preserve_inventory_but_real_disconnects_clear_it() {
        assert!(device_reply_inventory(DeviceReply {ok:false,data:Some(AudioDeviceLists::default())}).is_none());
        assert!(device_reply_inventory(DeviceReply {ok:true,data:None}).is_none());
        assert!(serde_json::from_value::<DeviceReply>(serde_json::json!({"ok":true,"data":{}})).is_err());
        let good=AudioDevice {id:"mic-id".into(),name:"Maono DM40".into()};
        assert!(device_reply_inventory(DeviceReply {ok:true,data:Some(AudioDeviceLists {inputs:vec![good.clone(),good],outputs:vec![]})}).is_none());
        assert!(device_reply_inventory(DeviceReply {ok:true,data:Some(AudioDeviceLists::default())})==Some(AudioDeviceLists::default()));
    }
}
