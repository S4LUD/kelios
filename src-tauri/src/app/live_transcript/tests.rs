use super::*;
fn document() -> Document {
    Document {
        version: 1,
        id: uuid::Uuid::new_v4().to_string(),
        created_ms: 1000,
        elapsed_ms: 5000,
        segments: vec![
            Segment {
                id: 0,
                source: "microphone".into(),
                start_ms: 2000,
                end_ms: 3000,
                text: "Hello — meeting notes 🎬".into(),
            },
            Segment {
                id: 1,
                source: "system".into(),
                start_ms: 1000,
                end_ms: 1500,
                text: "Welcome everyone.".into(),
            },
        ],
    }
}
#[test]
fn transcript_recovery_preserves_unicode_and_exports_sources_chronologically() {
    let root = tempfile::tempdir().unwrap();
    let document = document();
    store::save(root.path(), &document).unwrap();
    let recovered = store::load(root.path(), &document.id).unwrap();
    assert_eq!(recovered.segments[0].text, document.segments[0].text);
    assert_eq!(store::list(root.path()).len(), 1);
    let srt = store::export(&recovered, "srt").unwrap();
    assert!(srt.starts_with("1\n00:00:01,000 --> 00:00:01,500\nMeeting audio: Welcome everyone."));
    assert!(srt.contains("00:00:02,000 --> 00:00:03,000\nMicrophone: Hello — meeting notes 🎬"));
    assert!(store::load(root.path(), "../other").is_err());
    let mut malformed = document.clone();
    malformed.id = "../outside".into();
    assert!(store::save(root.path(), &malformed).is_err());
    let mut resumed = Runtime::default();
    resumed.load(root.path());
    assert_eq!(resumed.document.unwrap().id, document.id);
}
#[test]
fn polling_a_changed_document_resets_the_cursor_and_keeps_updates_bounded() {
    let document = document();
    let id = document.id.clone();
    let state = Runtime {
        document: Some(document),
        ..Default::default()
    };
    assert_eq!(snapshot(&state, Some(&id), 1).segments.len(), 1);
    assert_eq!(
        snapshot(&state, Some("different-session"), 9999)
            .segments
            .len(),
        2
    );
    assert!(snapshot(&state, Some(&id), 2).segments.is_empty());
}
#[cfg(windows)]
#[test]
fn partial_speech_is_not_saved_as_final_and_a_committed_segment_is_recoverable() {
    let root = tempfile::tempdir().unwrap();
    let doc = document();
    let id = doc.id.clone();
    let state = Arc::new(Mutex::new(Runtime {
        document: Some(doc),
        ..Default::default()
    }));
    process::apply(
        kelios_transcript_worker::Event::Partial {
            source: "microphone".into(),
            text: "unfinished".into(),
        },
        &state,
        &id,
        root.path(),
    )
    .unwrap();
    assert_eq!(
        state
            .lock()
            .unwrap()
            .document
            .as_ref()
            .unwrap()
            .segments
            .len(),
        2
    );
    process::apply(
        kelios_transcript_worker::Event::Segment {
            source: "system".into(),
            start_ms: 3500,
            end_ms: 4500,
            text: "Final sentence.".into(),
        },
        &state,
        &id,
        root.path(),
    )
    .unwrap();
    assert_eq!(
        store::load(root.path(), &id).unwrap().segments[2].text,
        "Final sentence."
    );
    assert!(process::apply(
        kelios_transcript_worker::Event::Done,
        &state,
        "stale-session",
        root.path()
    )
    .is_err());
}
