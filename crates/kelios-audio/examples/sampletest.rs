//! Temporary: main-thread vs worker-thread sampler comparison.
fn main() {
    let peak_main = kelios_audio::sample_input_level(None, 800);
    println!("MAIN peak={peak_main:.3}");
    let h = std::thread::spawn(|| kelios_audio::sample_input_level(None, 800));
    println!("WORKER peak={:.3}", h.join().unwrap());
}
