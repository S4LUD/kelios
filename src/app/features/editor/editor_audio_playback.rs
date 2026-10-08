use super::*;

#[derive(Clone)]
struct AudioRoute {
    media: web_sys::HtmlMediaElement,
    _source: web_sys::MediaElementAudioSourceNode,
    gain: web_sys::GainNode,
}

#[derive(Clone, Copy)]
struct EditorAudioGraph {
    context: Signal<Option<web_sys::AudioContext>>,
    routes: Signal<Vec<AudioRoute>>,
    error: Signal<String>,
    resuming: Signal<bool>,
}

pub(super) fn use_editor_audio_graph(error: Signal<String>) {
    let context = use_signal(|| None::<web_sys::AudioContext>);
    let routes = use_signal(Vec::<AudioRoute>::new);
    let resuming = use_signal(|| false);
    use_context_provider(|| EditorAudioGraph {
        context,
        routes,
        error,
        resuming,
    });
    use_drop(move || {
        if let Some(context) = context.read().as_ref() {
            let _ = context.close();
        }
    });
}

/// One gain node per media element; never recreate an AudioContext per click
/// or slider event. This preserves >100% gain and matches the export's sum.
pub(super) fn set_editor_audio_gain(media: &web_sys::HtmlMediaElement, gain: f64, playing: bool) {
    let Some(mut graph) = try_consume_context::<EditorAudioGraph>() else {
        media.set_volume(gain.clamp(0.0, 1.0));
        return;
    };
    let result = (|| -> Result<(), JsValue> {
        let existing_context = graph.context.read().clone();
        let context = if let Some(context) = existing_context {
            context
        } else {
            let context = web_sys::AudioContext::new()?;
            graph.context.set(Some(context.clone()));
            context
        };
        let existing = graph
            .routes
            .read()
            .iter()
            .find(|route| route.media == *media)
            .cloned();
        let route = if let Some(route) = existing {
            route
        } else {
            let source = context.create_media_element_source(media)?;
            let node = context.create_gain()?;
            source.connect_with_audio_node(&node)?;
            node.connect_with_audio_node(&context.destination())?;
            let route = AudioRoute {
                media: media.clone(),
                _source: source,
                gain: node,
            };
            graph.routes.write().push(route.clone());
            route
        };
        media.set_volume(1.0);
        route.gain.gain().set_value(gain.clamp(0.0, 4.0) as f32);
        if playing
            && context.state() == web_sys::AudioContextState::Suspended
            && !(graph.resuming)()
        {
            let promise = context.resume()?;
            graph.resuming.set(true);
            dioxus::dioxus_core::Runtime::current().in_scope(graph.context.origin_scope(), || {
                spawn(async move {
                    let result = wasm_bindgen_futures::JsFuture::from(promise).await;
                    if graph.context.read().as_ref() == Some(&context) {
                        graph.resuming.set(false);
                        if let Err(reason) = result {
                            graph
                                .error
                                .set(format!("Audio preview could not resume: {reason:?}"));
                        }
                    }
                });
            });
        }
        Ok(())
    })();
    if let Err(reason) = result {
        media.set_volume(0.0);
        graph.error.set(format!(
            "Audio preview could not initialize its mixer: {reason:?}. Export audio is unaffected."
        ));
    }
}

pub(super) fn clear_editor_audio_routes() {
    let Some(mut graph) = try_consume_context::<EditorAudioGraph>() else {
        return;
    };
    for route in graph.routes.read().iter() {
        let _ = route.media.pause();
        let _ = route._source.disconnect();
        let _ = route.gain.disconnect();
    }
    graph.routes.write().clear();
    let context = graph.context.read().clone();
    if let Some(context) = context {
        let _ = context.close();
    }
    graph.context.set(None);
    graph.resuming.set(false);
}
