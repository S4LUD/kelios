use super::*;

fn sample_media(id:&str) -> Option<web_sys::HtmlMediaElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id(id)?
        .dyn_into()
        .ok()
}

fn playback_time(seconds: f64) -> String {
    let seconds = if seconds.is_finite() {
        seconds.max(0.0).floor() as u64
    } else {
        0
    };
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn sample_source_matches(expected:Option<&str>,attribute:Option<&str>,current:&str,resolved:&str)->bool {
    expected.is_some() && expected==attribute && current==resolved
}

#[component]
pub(super) fn MicrophoneSamplePlayer(source: Option<String>, available: bool, #[props(default)] on_play:Option<EventHandler<()>>) -> Element {
    let player_id=use_signal(|| {
        static NEXT:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
        format!("{}-audio-sample-{}",module_path!().replace("::","-"),NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed))
    });
    let mut playing = use_signal(|| false);
    let mut play_pending = use_signal(|| false);
    let mut duration = use_signal(|| 0.0f64);
    let mut position = use_signal(|| 0.0f64);
    let mut error = use_signal(String::new);
    let mut expected_source = use_signal(|| source.clone());
    let mut generation = use_signal(|| 0u64);
    let effect_source = source.clone();
    use_effect(use_reactive!(|(effect_source, available)| {
        if let Some(audio) = sample_media(&player_id()) {
            let _ = audio.pause();
        }
        let next = *generation.peek() + 1;
        generation.set(next);
        expected_source.set(effect_source);
        playing.set(false);
        play_pending.set(false);
        position.set(0.0);
        duration.set(0.0);
        error.set(String::new());
        // Reload after resetting state so a cached local asset cannot deliver
        // metadata before the reset and leave the play button disabled.
        if let Some(audio)=sample_media(&player_id()) {audio.load();}
        let _ = available;
    }));
    use_drop(move || {
        if let Some(audio) = sample_media(&player_id()) {
            let _ = audio.pause();
        }
    });
    // Native timeupdate events can be sparse. Poll only while playing for a
    // smooth seek indicator without recreating the audio element or source.
    use_future(move || async move {
        loop {
            sleep_ms(50).await;
            if !*playing.peek() {
                continue;
            }
            if let Some(audio) = sample_media(&player_id()) {
                let current = audio.current_time();
                if current.is_finite() {
                    position.set(current.max(0.0));
                }
            }
        }
    });
    let ready = available && source.is_some() && duration() > 0.0;
    rsx! {
        div { class: "mic-test-playback", role: "group", aria_label: "Audio sample player",
            button { class: "mic-test-play", disabled: !ready || play_pending(),
                aria_label: if playing() { "Pause sample" } else if duration() > 0.0 && position() >= duration() { "Replay sample" } else { "Play sample" },
                title: if playing() { "Pause" } else { "Play" },
                onclick: move |_| async move {
                    let Some(audio) = sample_media(&player_id()) else { return; };
                    if !audio.paused() { let _ = audio.pause(); return; }
                    if duration() > 0.0 && audio.current_time() >= duration() - 0.03 { audio.set_current_time(0.0); position.set(0.0); }
                    let current_generation = generation();
                    error.set(String::new()); play_pending.set(true);
                    let result = match audio.play() {
                        Ok(promise) => wasm_bindgen_futures::JsFuture::from(promise).await.map(|_| ()),
                        Err(error) => Err(error),
                    };
                    if generation() != current_generation { return; }
                    play_pending.set(false);
                    if result.is_err() { error.set("Could not play this sample. Try again.".into()); playing.set(false); }
                },
                if playing() { Pause { size: 15 } } else { Play { size: 15 } }
            }
            input { class: "mic-test-seek", r#type: "range", min: "0", max: "{duration}", step: "0.01",
                style: format!("--settings-slider-fill: {}%;", if duration() > 0.0 { (position() / duration() * 100.0).clamp(0.0, 100.0) } else { 0.0 }),
                value: "{position}", disabled: !ready, aria_label: "Sample playback position",
                oninput: move |event| {
                    if let Ok(value) = event.value().parse::<f64>() && value.is_finite() && *duration.peek() > 0.0 {
                        let value = value.clamp(0.0, *duration.peek());
                        if let Some(audio) = sample_media(&player_id()) { audio.set_current_time(value); position.set(value); }
                    }
                }
            }
            span { class: "mic-test-time", "{playback_time(position())} / {playback_time(duration())}" }
            audio { id:"{player_id}",class: "mic-test-player", src: source, hidden: true, preload: "auto",
                onloadedmetadata: move |_| {
                    if let Some(audio) = sample_media(&player_id()) {
                        let expected = expected_source.peek().clone();
                        if !sample_source_matches(expected.as_deref(),audio.get_attribute("src").as_deref(),&audio.current_src(),&audio.src()) {return;}
                        let seconds = audio.duration();
                        if seconds.is_finite() && seconds > 0.0 { duration.set(seconds); }
                        else { error.set("This sample has no playable audio.".into()); }
                    }
                },
                onplay: move |_| {
                    // Only one comparison/sample should be audible at a time.
                    if let Some(document)=web_sys::window().and_then(|w|w.document()) {
                        if let Ok(samples)=document.query_selector_all("audio.mic-test-player") {
                            for index in 0..samples.length() {
                                if let Some(other)=samples.item(index).and_then(|node|node.dyn_into::<web_sys::HtmlMediaElement>().ok()) {
                                    if other.id()!=player_id() {let _=other.pause();}
                                }
                            }
                        }
                    }
                    if let Some(callback)=on_play {callback.call(());}
                    playing.set(true);
                },
                onpause: move |_| playing.set(false),
                onended: move |_| { playing.set(false); position.set(*duration.peek()); },
                onseeked: move |_| { if let Some(audio) = sample_media(&player_id()) { position.set(audio.current_time()); } },
                onerror: move |_| { if expected_source.peek().is_some() { playing.set(false); error.set("Could not load this sample. Try again.".into()); } },
            }
        }
        if !error.read().is_empty() { p { class: "mic-test-error", role: "alert", "{error}" } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn playback_time_is_stable_and_rejects_invalid_metadata() {
        assert_eq!(playback_time(0.0), "0:00");
        assert_eq!(playback_time(9.9), "0:09");
        assert_eq!(playback_time(30.0), "0:30");
        assert_eq!(playback_time(f64::NAN), "0:00");
        assert_eq!(playback_time(f64::INFINITY), "0:00");
        assert_eq!(playback_time(-1.0), "0:00");
    }
    #[test]
    fn bundled_relative_sources_accept_resolved_urls_but_ignore_old_metadata() {
        let relative="/assets/voice-af.wav";let resolved="http://tauri.localhost/assets/voice-af.wav";
        assert!(sample_source_matches(Some(relative),Some(relative),resolved,resolved));
        assert!(!sample_source_matches(Some(relative),Some(relative),"http://tauri.localhost/assets/old.wav",resolved));
        assert!(!sample_source_matches(None,None,"",""));
        assert!(!sample_source_matches(Some(relative),Some("/assets/old.wav"),resolved,resolved));
    }
}
