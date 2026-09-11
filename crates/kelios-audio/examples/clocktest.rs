//! Temporary: sample GetCurrentPadding every 10ms for 5s (engine clock check).
use std::time::{Duration, Instant};
use wasapi::*;

fn main() {
    let _ = wasapi::initialize_mta();
    let enumerator = DeviceEnumerator::new().expect("enumerator");
    let device = enumerator
        .get_default_device(&Direction::Capture)
        .expect("device");
    let mut client = device.get_iaudioclient().expect("client");
    let fmt = WaveFormat::new(32, 32, &SampleType::Float, 48000, 2, None);
    let (_def, min) = client.get_device_period().expect("period");
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: min,
    };
    client
        .initialize_client(&fmt, &Direction::Capture, &mode)
        .expect("init");
    let _event = client.set_get_eventhandle().expect("event");
    client.start_stream().expect("start");
    let t0 = Instant::now();
    let mut last = 0u32;
    let mut frozen_ms = 0u64;
    while t0.elapsed() < Duration::from_secs(5) {
        let pad = client.get_current_padding().unwrap_or(99999);
        if pad == last {
            frozen_ms += 10;
        } else {
            if frozen_ms >= 100 {
                println!("froze for {frozen_ms}ms (pad stuck at {last})");
            }
            frozen_ms = 0;
            last = pad;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    println!("done. final frozen={frozen_ms}ms last_pad={last}");
}
