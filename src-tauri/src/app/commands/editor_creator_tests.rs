#[cfg(test)]
mod creator_qualification_tests {
    use super::*;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let p =
                std::env::temp_dir().join(format!("kelios-creator-tests-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn ffmpeg() -> std::process::Command {
        let mut command = std::process::Command::new(
            std::env::var_os("KELIOS_FFMPEG").unwrap_or_else(|| "ffmpeg".into()),
        );
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        command
    }
    #[test]
    fn serial_renders_isolate_failures_cancel_and_preserve_social_sources() {
        let fixture = Fixture::new();
        let source = fixture.0.join("screen.mp4");
        assert!(
            ffmpeg()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=blue:s=640x360:r=30",
                    "-t",
                    "0.2",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                    "-y"
                ])
                .arg(&source)
                .status()
                .unwrap()
                .success()
        );
        let raw = std::fs::read(&source).unwrap();
        let mut original = ProjectManifest::new("social", 0.2, 30);
        original.add_recording_track(TrackKind::Screen, "screen.mp4");
        let sizes = std::collections::HashMap::from([("asset-screen".into(), (640, 360))]);
        let mut outcomes = Vec::new();
        for (index, aspect) in [
            kelios_project::OutputAspect::Wide,
            kelios_project::OutputAspect::Square,
            kelios_project::OutputAspect::Portrait,
        ]
        .into_iter()
        .enumerate()
        {
            let project = kelios_project::social_version(&original, aspect, &sizes).unwrap();
            let path = if index == 1 {
                fixture.0.join("missing.mp4")
            } else {
                source.clone()
            };
            let destination = fixture.0.join(format!("{index}.mp4"));
            let result = execute_batch_render(
                BatchRender {
                    source: fixture.0.to_string_lossy().into_owned(),
                    format: format!("{aspect:?}"),
                    project,
                    assets: vec![("asset-screen".into(), path)],
                    destination: destination.clone(),
                    quality: kelios_encode::EditorExportQuality::Standard,
                },
                Arc::new(AtomicBool::new(false)),
                Arc::new(AtomicU64::new(0)),
            );
            outcomes.push(result.is_ok());
            if result.is_ok() {
                let probe = kelios_encode::probe_media(&destination).unwrap();
                let ratio = f64::from(probe.width.unwrap()) / f64::from(probe.height.unwrap());
                assert!(
                    (ratio
                        - if aspect == kelios_project::OutputAspect::Wide {
                            16. / 9.
                        } else {
                            9. / 16.
                        })
                    .abs()
                        < 0.01
                );
            }
        }
        assert_eq!(outcomes, [true, false, true]);
        assert_eq!(std::fs::read(&source).unwrap(), raw);
        assert_eq!(original.tracks[0].clips[0].visual.crop_left, 0);
        let destination = fixture.0.join("canceled.mp4");
        assert!(
            execute_batch_render(
                BatchRender {
                    source: String::new(),
                    format: "source".into(),
                    project: original,
                    assets: vec![("asset-screen".into(), source)],
                    destination: destination.clone(),
                    quality: kelios_encode::EditorExportQuality::Standard
                },
                Arc::new(AtomicBool::new(true)),
                Arc::new(AtomicU64::new(0))
            )
            .is_err()
        );
        assert!(!destination.exists());
    }
    #[test]
    fn existing_audio_enhancement_preserves_duration_raw_bytes_and_cancel_cleanup() {
        let fixture = Fixture::new();
        let source = fixture.0.join("input.wav");
        let canonical = fixture.0.join("raw.wav");
        assert!(
            ffmpeg()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:sample_rate=16000",
                    "-t",
                    "0.2",
                    "-c:a",
                    "pcm_s16le",
                    "-y"
                ])
                .arg(&source)
                .status()
                .unwrap()
                .success()
        );
        let original = std::fs::read(&source).unwrap();
        kelios_encode::decode_creator_audio(&source, &canonical, &AtomicBool::new(false)).unwrap();
        for (index, backend) in [
            kelios_audio::NoiseSuppression::Rnnoise,
            kelios_audio::NoiseSuppression::DeepFilterNet3,
        ]
        .into_iter()
        .enumerate()
        {
            let output = fixture.0.join(format!("enhanced-{index}.wav"));
            let progress = AtomicU64::new(0);
            kelios_audio::process_recorded_microphone_controlled(
                &canonical,
                &output,
                None,
                kelios_audio::VoiceProcessing::Standard,
                backend,
                &AtomicBool::new(false),
                &progress,
            )
            .unwrap();
            assert_eq!(
                std::fs::metadata(&canonical).unwrap().len(),
                std::fs::metadata(&output).unwrap().len()
            );
            assert_eq!(progress.load(Ordering::Acquire), 1000);
            assert_eq!(std::fs::read(&source).unwrap(), original);
        }
        let canceled = fixture.0.join("canceled.wav");
        assert!(
            kelios_audio::process_recorded_microphone_controlled(
                &canonical,
                &canceled,
                None,
                kelios_audio::VoiceProcessing::Standard,
                kelios_audio::NoiseSuppression::Rnnoise,
                &AtomicBool::new(true),
                &AtomicU64::new(0)
            )
            .is_err()
        );
        assert!(!canceled.exists());
    }
    #[test]
    fn automation_boundaries_require_native_pro_local_captions_and_owned_revision() {
        for source in [
            include_str!("editor_captions.rs"),
            include_str!("editor_voice.rs"),
            include_str!("editor_creator_tools.rs"),
            include_str!("editor_batch_export.rs"),
        ] {
            assert!(source.contains("editor_proposal_caller_allowed"));
            assert!(source.contains("native_feature_access"));
            assert!(source.contains(".require("));
        }
        let compact=|source:&str|source.chars().filter(|c|!c.is_whitespace()).collect::<String>();
        let captions = compact(include_str!("editor_captions.rs"));
        // Captions are local-only. Do not require obsolete cloud consent or
        // generation counters: EditorRevision now owns the complete job.
        assert!(captions.contains("local_speech::Recognizer::open_cancellable"));
        for cloud_dependency in ["approve_cloud_audio", "credential_target", "ai_connection::", "reqwest::"] {
            assert!(!captions.contains(cloud_dependency), "Captions must stay local: {cloud_dependency}");
        }
        assert!(captions.contains("expected_revision.require_current"));
        assert!(captions.contains("job.revision.require_current"));
        assert!(captions.contains("current.output_path!=job.output_path"));
        assert!(captions.contains("job.cancel.load"));
        assert!(captions.contains("persist_editor_candidate"));
        let voice = compact(include_str!("editor_voice.rs"));
        assert!(voice.contains("job.revision.require_current"));
        assert!(voice.contains("persist_editor_candidate"));
        assert!(voice.contains("cancel.load"));
        let batch = compact(concat!(
            include_str!("editor_batch_export.rs"),
            include_str!("editor_batch_export/worker.rs")
        ));
        assert!(batch.contains("approve_reframing"));
        assert!(batch.contains("state.14.lock()"));
        assert!(
            !batch
                .split("for(index,render)")
                .nth(1)
                .unwrap()
                .split("#[tauri::command]")
                .next()
                .unwrap()
                .contains("native_feature_access")
        );
        assert!(
            !licensing::policy::FeatureAccess::default()
                .allows(licensing::policy::Feature::CreatorTools)
        );
    }
    #[test]
    fn stored_presets_reject_unknown_fields_and_never_embed_media_paths() {
        let fixture = Fixture::new();
        let mut project = ProjectManifest::new("brand", 1., 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        let preset =
            kelios_project::BrandPreset::capture("Channel".into(), &project, "high".into())
                .unwrap();
        let stored = StoredBrandPreset {
            id: uuid::Uuid::new_v4().to_string(),
            preset,
        };
        let path = fixture.0.join(format!("{}.json", stored.id));
        let bytes = serde_json::to_vec(&stored).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("screen.mp4"));
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(read_creator_preset(&path).unwrap().preset, stored.preset);
        let mut value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        value["preset"]["external_path"] = serde_json::json!("C:/private/file");
        std::fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        assert!(read_creator_preset(&path).is_err());
    }
    #[test]
    fn retries_keep_only_exact_failed_jobs_and_do_not_expand_the_format_matrix() {
        let recipes = vec![
            BatchRetryItem {
                source: "a".into(),
                format: "wide".into(),
            },
            BatchRetryItem {
                source: "a".into(),
                format: "portrait".into(),
            },
            BatchRetryItem {
                source: "b".into(),
                format: "square".into(),
            },
        ];
        let items = recipes
            .iter()
            .zip(["complete", "failed", "canceled"])
            .map(|(r, state)| BatchItemStatus {
                name: r.source.clone(),
                format: r.format.clone(),
                state: state.into(),
                progress: 0,
                error: None,
                destination: String::new(),
            })
            .collect();
        let queue = BatchQueue {
            id: "synthetic".into(),
            cancel: Arc::new(AtomicBool::new(false)),
            item_cancel: recipes
                .iter()
                .map(|_| Arc::new(AtomicBool::new(false)))
                .collect(),
            retry: recipes.clone(),
            directory: PathBuf::new(),
            quality: "high".into(),
            items: Arc::new(Mutex::new(items)),
            finished: Arc::new(AtomicBool::new(false)),
        };
        assert!(batch_retry_requests(&queue, None).is_err());
        queue.finished.store(true, Ordering::Release);
        assert_eq!(batch_retry_requests(&queue, None).unwrap(), recipes[1..]);
        assert_eq!(
            batch_retry_requests(&queue, Some(1)).unwrap(),
            vec![recipes[1].clone()]
        );
        assert!(batch_retry_requests(&queue, Some(0)).is_err());
        assert!(batch_retry_requests(&queue, Some(99)).is_err());
        queue.item_cancel[1].store(true, Ordering::Release);
        assert!(!queue.item_cancel[0].load(Ordering::Acquire));
        assert!(!queue.cancel.load(Ordering::Acquire));
    }
}
