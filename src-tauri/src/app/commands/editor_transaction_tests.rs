#[cfg(test)]
mod editor_transaction_tests {
    use super::*;

    #[test]
    fn region_blur_is_durable_and_preserved_by_undo_redo() {
        let mut fixture=Fixture::new();
        std::fs::write(fixture.store.assets.join("blur.svg"),b"immutable blur marker").unwrap();
        fixture.original.assets.push(kelios_project::ProjectAsset{id:"blur".into(),kind:kelios_project::AssetKind::Image,display_name:Some("Blur region".into()),is_element:true,generated:true,relative_path:"blur.svg".into(),duration_ticks:5_000_000,waveform:None});
        fixture.original.apply_edit(EditOperation::AddAssetToTimeline{asset_id:"blur".into(),timeline_start_ticks:1_000_000,as_element:true}).unwrap();
        let clip=fixture.original.tracks.iter_mut().find(|t|t.kind==TrackKind::Stickers).unwrap().clips.first_mut().unwrap();
        clip.visual.scale_milli=300;
        clip.visual.region_blur=Some(kelios_project::RegionBlur{height_milli:200,strength_percent:60});
        let id=clip.id.clone();
        editor_atomic_write(&fixture.store.manifest,&serde_json::to_vec(&fixture.original).unwrap()).unwrap();
        let mut candidate=fixture.original.clone();
        candidate.apply_edit(EditOperation::PatchElementVisual{clip_id:id,patch:kelios_project::ElementVisualPatch{position_x_milli:Some(100),region_blur:Some(kelios_project::RegionBlur{height_milli:400,strength_percent:90}),..Default::default()}}).unwrap();
        let base=fixture.store.fingerprint(&fixture.original,&AtomicBool::new(false),false).unwrap().0;
        fixture.store.commit(&uuid::Uuid::new_v4().to_string(),&fixture.original,&candidate,&base,&editor_digest(b"region-blur"),kelios_project::encode_manifest(&candidate).unwrap(),&[],&AtomicBool::new(false),|_|Ok(())).unwrap();
        assert_eq!(fixture.read(),candidate);
        let mut history=EditorHistory::default();history.push_undo(EditorHistoryEntry{project:fixture.original.clone(),label:"Changed blur region".into()});
        let undone=history.restore_steps(candidate.clone(),true,1).unwrap();assert_eq!(undone,fixture.original);
        assert_eq!(history.restore_steps(undone,false,1).unwrap(),candidate);
        assert_eq!(std::fs::read(fixture.store.assets.join("blur.svg")).unwrap(),b"immutable blur marker");
    }

    #[test]
    fn image_duration_is_one_durable_undo_redo_step() {
        let mut fixture=Fixture::new();
        std::fs::write(fixture.store.assets.join("still.png"),b"immutable image data").unwrap();
        fixture.original.assets.push(kelios_project::ProjectAsset{id:"photo".into(),kind:kelios_project::AssetKind::Image,display_name:None,is_element:false,generated:false,relative_path:"still.png".into(),duration_ticks:1_000_000,waveform:None});
        fixture.original.apply_edit(EditOperation::AppendAssetToVideoTrack{asset_id:"photo".into()}).unwrap();
        editor_atomic_write(&fixture.store.manifest,&serde_json::to_vec(&fixture.original).unwrap()).unwrap();
        let id=fixture.original.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.asset_id=="photo").unwrap().id.clone();
        let mut candidate=fixture.original.clone();candidate.apply_edit(EditOperation::TrimEnd{clip_id:id,delta_ticks:-3_000_000}).unwrap();
        let base=fixture.store.fingerprint(&fixture.original,&AtomicBool::new(false),false).unwrap().0;
        fixture.store.commit(&uuid::Uuid::new_v4().to_string(),&fixture.original,&candidate,&base,&editor_digest(b"image-duration"),serde_json::to_vec(&candidate).unwrap(),&[],&AtomicBool::new(false),|_|Ok(())).unwrap();
        assert_eq!(fixture.read(),candidate);
        let mut history=EditorHistory::default();history.push_undo(EditorHistoryEntry{project:fixture.original.clone(),label:"Changed image duration".into()});
        let undone=history.restore_steps(candidate.clone(),true,1).unwrap();assert_eq!(undone,fixture.original);
        assert_eq!(history.restore_steps(undone,false,1).unwrap(),candidate);
        assert_eq!(std::fs::read(fixture.store.assets.join("still.png")).unwrap(),b"immutable image data");
    }

    #[test]
    fn inserted_transition_is_durable_and_one_history_transaction() {
        let fixture=Fixture::new();let id=uuid::Uuid::new_v4().to_string();
        let steps=vec![EditorBatchStep::Split {clip:"clip-screen".into(),timeline_ticks:5_000_000,right_alias:"right".into()},EditorBatchStep::Edit {operation:EditOperation::SetTransitions {scope:kelios_project::TransitionEditScope::AllCuts {track_id:"track-screen".into()},transition:Some(kelios_project::ClipTransition { speed_base_duration_ticks: None,kind:kelios_project::TransitionKind::Fade,duration_ticks:1_000_000,inserted:true})}}];
        let (candidate,assets)=compile_editor_steps(&fixture.original,&steps,&id,"generated",|_|unreachable!(),&AtomicBool::new(false)).unwrap();
        assert_eq!(candidate.duration_ticks,fixture.original.duration_ticks+1_000_000);
        let base=fixture.store.fingerprint(&fixture.original,&AtomicBool::new(false),false).unwrap().0;
        fixture.store.commit(&id,&fixture.original,&candidate,&base,&editor_digest(b"inserted-transition"),kelios_project::encode_manifest(&candidate).unwrap(),&assets,&AtomicBool::new(false),|_|Ok(())).unwrap();
        assert_eq!(fixture.read(),candidate);
        let mut history=EditorHistory::default();
        history.push_undo(EditorHistoryEntry {project:fixture.original.clone(),label:"Inserted transition".into()});
        let undone=history.restore_steps(candidate.clone(),true,1).unwrap();assert_eq!(undone,fixture.original);
        assert_eq!(history.restore_steps(undone,false,1).unwrap(),candidate);
        assert_eq!(std::fs::read(fixture.store.assets.join("screen.mp4")).unwrap(),b"immutable source data");
    }

    #[test]
    fn scoped_transitions_compile_transactionally_and_restore_history_snapshots() {
        let fixture=Fixture::new();
        let operation=EditOperation::SetTransitions {
            scope:kelios_project::TransitionEditScope::AllCuts {track_id:"track-screen".into()},
            transition:Some(kelios_project::ClipTransition { speed_base_duration_ticks: None, inserted: false,kind:kelios_project::TransitionKind::Fade,duration_ticks:300_000}),
        };
        let rejected=compile_editor_steps(&fixture.original,&[EditorBatchStep::Edit {operation:operation.clone()}],
            &uuid::Uuid::new_v4().to_string(),"generated",|_|unreachable!(),&AtomicBool::new(false));
        assert!(rejected.is_err());
        assert_eq!(fixture.read(),fixture.original,"An invalid boundary must not mutate the saved project");
        let mut before=fixture.original.clone();
        before.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:5_000_000}).unwrap();
        let (compiled,assets)=compile_editor_steps(&before,&[EditorBatchStep::Edit {operation:operation.clone()}],
            &uuid::Uuid::new_v4().to_string(),"generated",|_|unreachable!(),&AtomicBool::new(false)).unwrap();
        assert!(assets.is_empty());
        let mut candidate=before.clone();
        candidate.apply_edit(operation).unwrap();
        assert_eq!(compiled,candidate);
        let mut history=EditorHistory::default();
        history.push_undo(EditorHistoryEntry {project:before.clone(),label:"Changed transitions at all cuts".into()});
        let undone=history.restore_steps(candidate.clone(),true,1).unwrap();
        assert_eq!(undone,before);
        assert_eq!(history.restore_steps(undone,false,1).unwrap(),candidate);
        assert_eq!(std::fs::read(fixture.store.assets.join("screen.mp4")).unwrap(),b"immutable source data");
    }

    #[test]
    fn duplicate_main_video_compiles_commits_and_restores_in_one_history_step() {
        let fixture=Fixture::new();
        let id=uuid::Uuid::new_v4().to_string();
        let (candidate,assets)=compile_editor_steps(&fixture.original,&[EditorBatchStep::Edit {operation:EditOperation::DuplicateVideo {clip_id:"clip-screen".into()}}],&id,"generated",|_|unreachable!(),&AtomicBool::new(false)).unwrap();
        assert!(assets.is_empty());
        assert_eq!(candidate.tracks[0].clips.len(),2);
        assert_eq!(candidate.duration_ticks,fixture.original.duration_ticks*2);
        let base=fixture.store.fingerprint(&fixture.original,&AtomicBool::new(false),false).unwrap().0;
        fixture.store.commit(&id,&fixture.original,&candidate,&base,&editor_digest(b"duplicate-main-video"),kelios_project::encode_manifest(&candidate).unwrap(),&assets,&AtomicBool::new(false),|_|Ok(())).unwrap();
        assert_eq!(fixture.read(),candidate);
        let mut history=EditorHistory::default();
        history.push_undo(EditorHistoryEntry {project:fixture.original.clone(),label:"Duplicated video clip".into()});
        let undone=history.restore_steps(candidate.clone(),true,1).unwrap();
        assert_eq!(undone,fixture.original);
        assert_eq!(history.restore_steps(undone,false,1).unwrap(),candidate);
        assert_eq!(std::fs::read(fixture.store.assets.join("screen.mp4")).unwrap(),b"immutable source data");
    }

    #[test]
    fn deleting_last_main_video_is_durable_recoverable_and_undoable() {
        let fixture=Fixture::new();
        let mut candidate=fixture.original.clone();
        candidate.apply_edit(EditOperation::DeleteClip {clip_id:"clip-screen".into()}).unwrap();
        assert!(!candidate.has_timeline_content());
        assert_eq!(candidate.duration_ticks,0);
        let base=fixture.store.fingerprint(&fixture.original,&AtomicBool::new(false),false).unwrap().0;
        fixture.store.commit(&uuid::Uuid::new_v4().to_string(),&fixture.original,&candidate,&base,&editor_digest(b"delete-video"),
            kelios_project::encode_manifest(&candidate).unwrap(),&[],&AtomicBool::new(false),|_|Ok(())).unwrap();
        fixture.store.recover().unwrap();
        assert_eq!(fixture.read(),candidate);
        let mut history=EditorHistory::default();
        history.push_undo(EditorHistoryEntry {project:fixture.original.clone(),label:"Deleted clip".into()});
        let undone=history.restore_steps(candidate.clone(),true,1).unwrap();
        assert_eq!(undone,fixture.original);
        assert_eq!(history.restore_steps(undone,false,1).unwrap(),candidate);
        assert_eq!(std::fs::read(fixture.store.assets.join("screen.mp4")).unwrap(),b"immutable source data");
    }

    #[test]
    fn multi_selection_commit_is_one_durable_undo_redo_step() {
        let mut fixture=Fixture::new();
        for (start,end) in [(1_000_000,2_000_000),(2_000_000,3_000_000)] {
            fixture.original.apply_edit(EditOperation::AddCaption {start_ticks:start,end_ticks:end,text:"Hello".into()}).unwrap();
        }
        editor_atomic_write(&fixture.store.manifest,&serde_json::to_vec(&fixture.original).unwrap()).unwrap();
        let mut candidate=fixture.original.clone();
        let ids=candidate.transcripts.iter().flat_map(|track|&track.segments).map(|segment|format!("caption-segment:{}",segment.id)).collect();
        candidate.apply_edit(EditOperation::TransformSelection {ids,mode:kelios_project::SelectionTransform::Move,delta_ticks:1_000_000}).unwrap();
        let base=fixture.store.fingerprint(&fixture.original,&AtomicBool::new(false),false).unwrap().0;
        fixture.store.commit(&uuid::Uuid::new_v4().to_string(),&fixture.original,&candidate,&base,&editor_digest(b"manual-selection"),
            serde_json::to_vec(&candidate).unwrap(),&[],&AtomicBool::new(false),|_|Ok(())).unwrap();
        assert_eq!(fixture.read(),candidate);
        let mut history=EditorHistory::default();
        history.push_undo(EditorHistoryEntry {project:fixture.original.clone(),label:"Changed selected clips".into()});
        let undone=history.restore_steps(candidate.clone(),true,1).unwrap();assert_eq!(undone,fixture.original);
        let redone=history.restore_steps(undone,false,1).unwrap();assert_eq!(redone,candidate);
        assert_eq!(std::fs::read(fixture.store.assets.join("screen.mp4")).unwrap(),b"immutable source data");
    }

    #[test]
    fn legacy_manifest_larger_than_asset_budget_can_be_edited_and_recovered() {
        let fixture = Fixture::new();
        let mut legacy = serde_json::to_vec_pretty(&fixture.original).unwrap();
        legacy.resize(17 * 1024 * 1024, b' ');
        std::fs::write(&fixture.store.manifest, &legacy).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let (candidate, assets) = fixture.candidate(&id);
        let base = fixture.store.fingerprint(&fixture.original, &AtomicBool::new(false), false).unwrap().0;
        fixture.store.commit(&id, &fixture.original, &candidate, &base, "approval",
            kelios_project::encode_manifest(&candidate).unwrap(), &assets,
            &AtomicBool::new(false), |_| Ok(())).unwrap();
        fixture.store.recover().unwrap();
        assert_eq!(fixture.read(), candidate);
        assert_eq!(std::fs::read(fixture.store.assets.join("screen.mp4")).unwrap(), b"immutable source data");
        assert_eq!(MAX_TRANSACTION_PAYLOAD, 16 * 1024 * 1024);
    }

    #[test]
    fn generated_namespace_uses_canonical_roots_for_directory_and_file_projects() {
        let f = Fixture::new();
        // Fixture::root is a normal path; store.assets is canonical (verbatim
        // on Windows). They must not be compared before normalization.
        assert_eq!(editor_generated_assets_folder(&f.store, &f.root).unwrap(), "imports");
        assert_eq!(editor_generated_assets_folder(&f.store, &f.root.join("assets/screen.mp4")).unwrap(), ".kelios-imports/screen");
        assert!(editor_generated_assets_folder(&f.store, f.root.parent().unwrap()).is_err());
    }

    struct Fixture {
        root: PathBuf,
        store: EditorTransactionStore,
        original: ProjectManifest,
    }
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("kelios-phase1-{}", uuid::Uuid::new_v4()));
            Self::at(root)
        }
        fn at(root: PathBuf) -> Self {
            std::fs::create_dir_all(root.join("assets")).unwrap();
            std::fs::write(root.join("assets/screen.mp4"), b"immutable source data").unwrap();
            let mut original = ProjectManifest::new("transaction", 10.0, 30);
            original.add_recording_track(TrackKind::Screen, "screen.mp4");
            std::fs::write(
                root.join("project.json"),
                serde_json::to_vec(&original).unwrap(),
            )
            .unwrap();
            let store = EditorTransactionStore::new(
                root.join("project.json"),
                root.join("assets"),
                root.join("records"),
                false,
            )
            .unwrap();
            Self {
                root,
                store,
                original,
            }
        }
        fn candidate(&self, id: &str) -> (ProjectManifest, Vec<EditorStagedAsset>) {
            compile_editor_steps(
                &self.original,
                &[
                    EditorBatchStep::Text {
                        text: "Hello".into(),
                        timeline_ticks: 0,
                        alias: "title".into(),
                        replace_clip: None,
                    },
                    EditorBatchStep::Edit {
                        operation: EditOperation::SetVideoAdjustment {
                            property: kelios_project::VideoAdjustmentProperty::Brightness,
                            value: 20,
                        },
                    },
                ],
                id,
                "generated",
                |_| Ok(b"new immutable generated content".to_vec()),
                &AtomicBool::new(false),
            )
            .unwrap()
        }
        fn read(&self) -> ProjectManifest {
            serde_json::from_slice(&std::fs::read(&self.store.manifest).unwrap()).unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let target = self.root.canonicalize().unwrap();
            let temp = std::env::temp_dir().canonicalize().unwrap();
            assert!(
                target.parent() == Some(temp.as_path())
                    && target
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("kelios-phase1-")
            );
            let _ = std::fs::remove_dir_all(target);
        }
    }

    #[test]
    fn overlay_proposal_commit_and_grouped_undo_redo_preserve_original_assets() {
        let mut fixture=Fixture::new();
        fixture.original.add_recording_track(TrackKind::Camera,"camera.mp4");
        fixture.original.add_recording_track(TrackKind::Annotations,"annotations.json");
        let sidecar=serde_json::to_vec(&kelios_project::AnnotationDocument {version:1,snapshots:vec![]}).unwrap();
        std::fs::write(fixture.store.assets.join("camera.mp4"),b"original camera source").unwrap();
        std::fs::write(fixture.store.assets.join("annotations.json"),&sidecar).unwrap();
        editor_atomic_write(&fixture.store.manifest,&serde_json::to_vec(&fixture.original).unwrap()).unwrap();
        let calls=vec![
            EditorAiToolCall {name:"set_zoom".into(),arguments:serde_json::json!({"id":"z","start":"1000000","end":"3000000","enter":"100000","exit":"100000","scale_milli":2000,"focus_x":2500,"focus_y":7500})},
            EditorAiToolCall {name:"patch_camera".into(),arguments:serde_json::json!({"clip":"clip-camera","mask":"circle","composition":{"x_milli":100,"y_milli":100,"width_milli":200,"height_milli":200}})},
            EditorAiToolCall {name:"set_drawing_document".into(),arguments:serde_json::json!({"asset":"asset-annotations","snapshots":[{"at":"1000000","view_box":{"x":0,"y":0,"width":10000,"height":10000},"strokes":[{"id":"1","tool":"line","color":[0,255,0,255],"width_milli":10,"points":[{"x":1000,"y":5000},{"x":9000,"y":5000}]}]}]})},
        ];
        let steps=editor_ai_steps(calls,&fixture.original,&kelios_ai_contract::ReadPermission::default()).unwrap();
        let (candidate,assets)=compile_editor_steps(&fixture.original,&steps,"overlays","generated",|_|panic!("inline overlay edits need no source writes"),&AtomicBool::new(false)).unwrap();
        assert!(assets.is_empty());
        let base=fixture.store.fingerprint(&fixture.original,&AtomicBool::new(false),false).unwrap().0;
        fixture.store.commit(&uuid::Uuid::new_v4().to_string(),&fixture.original,&candidate,&base,&editor_digest(b"approval"),serde_json::to_vec(&candidate).unwrap(),&[],&AtomicBool::new(false),|_|Ok(())).unwrap();
        assert_eq!(fixture.read(),candidate);
        let mut history=EditorHistory::default();
        history.push_undo(EditorHistoryEntry {project:fixture.original.clone(),label:"Overlay proposal".into()});
        let undone=history.restore_steps(candidate.clone(),true,1).unwrap();
        assert_eq!(undone,fixture.original);
        let redone=history.restore_steps(undone,false,1).unwrap();
        assert_eq!(redone,candidate);
        assert_eq!(std::fs::read(fixture.store.assets.join("annotations.json")).unwrap(),sidecar);
        assert_eq!(std::fs::read(fixture.store.assets.join("camera.mp4")).unwrap(),b"original camera source");
    }

    #[test]
    fn every_commit_boundary_recovers_previous_or_complete_candidate() {
        for stop in [
            EditorCommitBoundary::Staged,
            EditorCommitBoundary::Journaled,
            EditorCommitBoundary::AssetPublished,
            EditorCommitBoundary::BeforeManifest,
            EditorCommitBoundary::ManifestPublished,
            EditorCommitBoundary::ReceiptPublished,
        ] {
            let fixture = Fixture::new();
            let id = uuid::Uuid::new_v4().to_string();
            let (candidate, assets) = fixture.candidate(&id);
            let base = fixture
                .store
                .fingerprint(&fixture.original, &AtomicBool::new(false), false)
                .unwrap()
                .0;
            assert!(fixture
                .store
                .commit(
                    &id,
                    &fixture.original,
                    &candidate,
                    &base,
                    "approval",
                    serde_json::to_vec(&candidate).unwrap(),
                    &assets,
                    &AtomicBool::new(false),
                    |point| if point == stop {
                        Err("simulated interrupted publication".into())
                    } else {
                        Ok(())
                    }
                )
                .is_err());
            fixture.store.recover().unwrap();
            let committed = matches!(
                stop,
                EditorCommitBoundary::ManifestPublished | EditorCommitBoundary::ReceiptPublished
            );
            assert_eq!(
                fixture.read(),
                if committed {
                    candidate
                } else {
                    fixture.original.clone()
                }
            );
            if let Some(receipt) = fixture.store.receipt(&id).unwrap() {
                assert_eq!(receipt.committed, committed);
            }
            assert_eq!(
                std::fs::read(fixture.root.join("assets/screen.mp4")).unwrap(),
                b"immutable source data"
            );
        }
    }

    #[test]
    fn replay_returns_receipt_without_overwriting_later_edits_or_accepting_new_approval() {
        let fixture = Fixture::new();
        let id = uuid::Uuid::new_v4().to_string();
        let (candidate, assets) = fixture.candidate(&id);
        let base = fixture
            .store
            .fingerprint(&fixture.original, &AtomicBool::new(false), false)
            .unwrap()
            .0;
        let payload = serde_json::to_vec(&candidate).unwrap();
        let receipt = fixture
            .store
            .commit(
                &id,
                &fixture.original,
                &candidate,
                &base,
                "approval",
                payload.clone(),
                &assets,
                &AtomicBool::new(false),
                |_| Ok(()),
            )
            .unwrap();
        let mut later = candidate.clone();
        later.project_id = "later edit".into();
        editor_atomic_write(
            &fixture.store.manifest,
            &serde_json::to_vec(&later).unwrap(),
        )
        .unwrap();
        assert_eq!(
            fixture
                .store
                .commit(
                    &id,
                    &fixture.original,
                    &candidate,
                    &base,
                    "approval",
                    payload.clone(),
                    &assets,
                    &AtomicBool::new(false),
                    |_| panic!("replay must not publish")
                )
                .unwrap(),
            receipt
        );
        assert_eq!(fixture.read(), later);
        assert!(fixture
            .store
            .commit(
                &id,
                &fixture.original,
                &candidate,
                &base,
                "wrong",
                payload,
                &assets,
                &AtomicBool::new(false),
                |_| Ok(())
            )
            .is_err());
    }

    #[test]
    fn external_same_length_asset_changes_and_manifest_changes_are_rejected() {
        let fixture = Fixture::new();
        let id = uuid::Uuid::new_v4().to_string();
        let (candidate, assets) = fixture.candidate(&id);
        let base = fixture
            .store
            .fingerprint(&fixture.original, &AtomicBool::new(false), false)
            .unwrap()
            .0;
        std::fs::write(
            fixture.root.join("assets/screen.mp4"),
            b"IMMUTABLE SOURCE DATA",
        )
        .unwrap();
        assert!(fixture
            .store
            .commit(
                &id,
                &fixture.original,
                &candidate,
                &base,
                "approval",
                serde_json::to_vec(&candidate).unwrap(),
                &assets,
                &AtomicBool::new(false),
                |_| Ok(())
            )
            .is_err());
        assert_eq!(fixture.read(), fixture.original);
        let base = fixture
            .store
            .fingerprint(&fixture.original, &AtomicBool::new(false), false)
            .unwrap()
            .0;
        editor_atomic_write(&fixture.store.manifest, b"external editor change").unwrap();
        assert!(fixture
            .store
            .commit(
                &id,
                &fixture.original,
                &candidate,
                &base,
                "approval",
                serde_json::to_vec(&candidate).unwrap(),
                &assets,
                &AtomicBool::new(false),
                |_| Ok(())
            )
            .is_err());
        assert_eq!(
            std::fs::read(&fixture.store.manifest).unwrap(),
            b"external editor change"
        );
    }

    #[test]
    fn cancel_before_publication_aborts_but_cancel_after_manifest_is_too_late() {
        for point in [
            EditorCommitBoundary::Journaled,
            EditorCommitBoundary::BeforeManifest,
            EditorCommitBoundary::ManifestPublished,
        ] {
            let fixture = Fixture::new();
            let id = uuid::Uuid::new_v4().to_string();
            let (candidate, assets) = fixture.candidate(&id);
            let base = fixture
                .store
                .fingerprint(&fixture.original, &AtomicBool::new(false), false)
                .unwrap()
                .0;
            let cancel = AtomicBool::new(false);
            let result = fixture.store.commit(
                &id,
                &fixture.original,
                &candidate,
                &base,
                "approval",
                serde_json::to_vec(&candidate).unwrap(),
                &assets,
                &cancel,
                |boundary| {
                    if boundary == point {
                        cancel.store(true, Ordering::Release);
                    }
                    Ok(())
                },
            );
            if point == EditorCommitBoundary::ManifestPublished {
                assert!(result.unwrap().committed);
                assert_eq!(fixture.read(), candidate);
            } else {
                assert!(result.is_err());
                fixture.store.recover().unwrap();
                assert_eq!(fixture.read(), fixture.original);
            }
        }
    }

    #[test]
    fn write_and_rename_failures_cannot_publish_partial_project() {
        let fixture = Fixture::new();
        let id = uuid::Uuid::new_v4().to_string();
        let (candidate, assets) = fixture.candidate(&id);
        let base = fixture
            .store
            .fingerprint(&fixture.original, &AtomicBool::new(false), false)
            .unwrap()
            .0;
        // An occupied directory causes a real filesystem write/replace failure.
        std::fs::create_dir(fixture.store.id_path("pending", &id).unwrap()).unwrap();
        assert!(fixture
            .store
            .commit(
                &id,
                &fixture.original,
                &candidate,
                &base,
                "approval",
                serde_json::to_vec(&candidate).unwrap(),
                &assets,
                &AtomicBool::new(false),
                |_| Ok(())
            )
            .is_err());
        assert_eq!(fixture.read(), fixture.original);
        let target = fixture.root.join("occupied");
        std::fs::create_dir(&target).unwrap();
        assert!(editor_atomic_write(&target, b"new data").is_err());
        assert!(target.is_dir());
    }

    #[test]
    fn partial_generated_file_and_injected_disk_full_preserve_original() {
        for point in [
            EditorCommitBoundary::Staged,
            EditorCommitBoundary::AssetPublished,
        ] {
            let fixture = Fixture::new();
            let id = uuid::Uuid::new_v4().to_string();
            let (candidate, assets) = fixture.candidate(&id);
            let base = fixture
                .store
                .fingerprint(&fixture.original, &AtomicBool::new(false), false)
                .unwrap()
                .0;
            let result = fixture.store.commit(
                &id,
                &fixture.original,
                &candidate,
                &base,
                "approval",
                serde_json::to_vec(&candidate).unwrap(),
                &assets,
                &AtomicBool::new(false),
                |boundary| {
                    if boundary == point {
                        if boundary == EditorCommitBoundary::AssetPublished {
                            std::fs::write(
                                fixture.store.assets.join(&assets[0].relative_path),
                                b"partial",
                            )
                            .unwrap();
                        }
                        Err(std::io::Error::from_raw_os_error(112).to_string())
                    } else {
                        Ok(())
                    }
                },
            );
            assert!(result.is_err());
            fixture.store.recover().unwrap();
            assert_eq!(fixture.read(), fixture.original);
        }
    }

    #[test]
    fn text_update_is_new_asset_and_one_undo_restores_old_bytes() {
        let fixture = Fixture::new();
        let id = uuid::Uuid::new_v4().to_string();
        let (original_text, original_assets) = fixture.candidate(&id);
        let base = fixture
            .store
            .fingerprint(&fixture.original, &AtomicBool::new(false), false)
            .unwrap()
            .0;
        fixture
            .store
            .commit(
                &id,
                &fixture.original,
                &original_text,
                &base,
                "approval",
                serde_json::to_vec(&original_text).unwrap(),
                &original_assets,
                &AtomicBool::new(false),
                |_| Ok(()),
            )
            .unwrap();
        let clip = original_text
            .tracks
            .iter()
            .find(|t| t.kind == TrackKind::Stickers)
            .unwrap()
            .clips[0]
            .id
            .clone();
        let next_id = uuid::Uuid::new_v4().to_string();
        let (updated, updated_assets) = compile_editor_steps(
            &original_text,
            &[EditorBatchStep::Text {
                text: "Updated".into(),
                timeline_ticks: 0,
                alias: "title".into(),
                replace_clip: Some(clip),
            }],
            &next_id,
            "generated",
            |_| Ok(b"different generated content".to_vec()),
            &AtomicBool::new(false),
        )
        .unwrap();
        let base = fixture
            .store
            .fingerprint(&original_text, &AtomicBool::new(false), false)
            .unwrap()
            .0;
        fixture
            .store
            .commit(
                &next_id,
                &original_text,
                &updated,
                &base,
                "approval",
                serde_json::to_vec(&updated).unwrap(),
                &updated_assets,
                &AtomicBool::new(false),
                |_| Ok(()),
            )
            .unwrap();
        let mut history = EditorHistory::default();
        history.push_undo(EditorHistoryEntry {
            project: original_text.clone(),
            label: "Proposal".into(),
        });
        let restored = history.restore_steps(updated, true, 1).unwrap();
        editor_atomic_write(
            &fixture.store.manifest,
            &serde_json::to_vec(&restored).unwrap(),
        )
        .unwrap();
        assert_eq!(fixture.read(), original_text);
        assert_eq!(
            std::fs::read(fixture.store.assets.join(&original_assets[0].relative_path)).unwrap(),
            b"new immutable generated content"
        );
        assert_eq!(
            std::fs::read(fixture.store.assets.join(&updated_assets[0].relative_path)).unwrap(),
            b"different generated content"
        );
    }

    #[test]
    fn generated_text_alias_can_be_placed_deterministically_before_atomic_commit() {
        let fixture = Fixture::new();
        let manifest_before = std::fs::read(&fixture.store.manifest).unwrap();
        let source_before = std::fs::read(fixture.root.join("assets/screen.mp4")).unwrap();
        let steps = vec![
            EditorBatchStep::Text { text: "Title".into(), timeline_ticks: 0,
                alias: "title".into(), replace_clip: None },
            EditorBatchStep::Edit { operation: EditOperation::PatchElementVisual {
                clip_id: "@title".into(), patch: kelios_project::ElementVisualPatch {
                    position_x_milli: Some(250), position_y_milli: Some(300),
                    scale_milli: Some(1500), ..Default::default()
                },
            } },
        ];
        let compile = |steps: &[EditorBatchStep]| compile_editor_steps(
            &fixture.original, steps, "deterministic-text", "generated",
            |_| Ok(b"staged generated title".to_vec()), &AtomicBool::new(false));
        let (candidate, assets) = compile(&steps).unwrap();
        assert_eq!(candidate, compile(&steps).unwrap().0);
        assert_eq!(assets.len(), 1);
        let clip = &candidate.tracks.iter().find(|track| track.kind == TrackKind::Stickers).unwrap().clips[0];
        assert_eq!(clip.visual.position_x_milli, 250);
        assert_eq!(clip.visual.position_y_milli, 300);
        assert_eq!(clip.visual.scale_milli, 1500);
        assert!(!clip.id.starts_with('@'));
        candidate.validate().unwrap();
        let mut invalid = steps;
        invalid.push(EditorBatchStep::Edit { operation: EditOperation::DeleteClip {
            clip_id: "@missing-final-operation".into(),
        } });
        assert!(compile(&invalid).is_err());
        assert_eq!(fixture.read(), fixture.original);
        assert_eq!(std::fs::read(&fixture.store.manifest).unwrap(), manifest_before);
        assert_eq!(std::fs::read(fixture.root.join("assets/screen.mp4")).unwrap(), source_before);
        assert!(!fixture.store.assets.join("generated").exists());
    }

    #[test]
    fn symbolic_split_references_and_base_range_order_are_deterministic() {
        let fixture = Fixture::new();
        let steps = [
            EditorBatchStep::Split {
                clip: "clip-screen".into(),
                timeline_ticks: 4_000_000,
                right_alias: "right".into(),
            },
            EditorBatchStep::Edit {
                operation: EditOperation::TrimEnd {
                    clip_id: "@right".into(),
                    delta_ticks: 1_000_000,
                },
            },
        ];
        let compile = || {
            compile_editor_steps(
                &fixture.original,
                &steps,
                "same-id",
                "generated",
                |_| unreachable!(),
                &AtomicBool::new(false),
            )
            .unwrap()
            .0
        };
        assert_eq!(compile(), compile());
        let (candidate, _) = compile_editor_steps(
            &fixture.original,
            &[EditorBatchStep::RemoveBaseRanges {
                ranges: vec![(1_000_000, 2_000_000), (5_000_000, 6_000_000)],
            }],
            "same-id",
            "generated",
            |_| unreachable!(),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(candidate.duration_ticks, 8_000_000);
        let source_starts: Vec<_> = candidate.tracks[0]
            .clips
            .iter()
            .map(|c| c.source_start_ticks)
            .collect();
        assert_eq!(source_starts, vec![0, 2_000_000, 6_000_000]);
        assert!(compile_editor_steps(
            &fixture.original,
            &[EditorBatchStep::Edit {
                operation: EditOperation::DeleteClip {
                    clip_id: "@missing".into()
                }
            }],
            "id",
            "generated",
            |_| unreachable!(),
            &AtomicBool::new(false)
        )
        .is_err());
    }

    #[test]
    fn traversal_resource_limits_and_unavailable_operations_fail_closed() {
        for path in ["../outside", "C:\\outside", "/outside", ""] {
            assert!(editor_safe_relative(path).is_err());
        }
        let fixture = Fixture::new();
        assert!(compile_editor_steps(
            &fixture.original,
            &[EditorBatchStep::Edit {
                operation: EditOperation::SetClipSpeed {
                    clip_id: "clip-screen".into(),
                    speed_milli: 1750
                }
            }],
            "id",
            "generated",
            |_| unreachable!(),
            &AtomicBool::new(false)
        )
        .is_err());
        let steps = vec![
            EditorBatchStep::Edit {
                operation: EditOperation::ResetVideoAdjustments
            };
            101
        ];
        assert!(compile_editor_steps(
            &fixture.original,
            &steps,
            "id",
            "generated",
            |_| unreachable!(),
            &AtomicBool::new(false)
        )
        .is_err());
    }

    #[test]
    fn combined_cache_recovery_validates_source_binding() {
        let fixture = Fixture::new();
        let mut store = EditorTransactionStore::new(
            fixture.root.join("combined.json"),
            fixture.store.assets.clone(),
            fixture.root.join("combined-records"),
            true,
        )
        .unwrap();
        let source = fixture
            .root
            .join("assets/screen.mp4")
            .canonicalize()
            .unwrap();
        store.source = Some(source.clone());
        let (source_len, source_modified_ms) = source_fingerprint(&source).unwrap();
        let payload = |project: &ProjectManifest| {
            serde_json::to_vec(&CombinedProjectCache {
                source_path: source.to_string_lossy().into_owned(),
                source_len,
                source_modified_ms,
                project: project.clone(),
            })
            .unwrap()
        };
        editor_atomic_write(&store.manifest, &payload(&fixture.original)).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let (candidate, assets) = fixture.candidate(&id);
        let base = store
            .fingerprint(&fixture.original, &AtomicBool::new(false), false)
            .unwrap()
            .0;
        assert!(store
            .commit(
                &id,
                &fixture.original,
                &candidate,
                &base,
                "approval",
                payload(&candidate),
                &assets,
                &AtomicBool::new(false),
                |point| if point == EditorCommitBoundary::ManifestPublished {
                    Err("crash".into())
                } else {
                    Ok(())
                }
            )
            .is_err());
        store.recover().unwrap();
        let recovered: CombinedProjectCache =
            serde_json::from_slice(&std::fs::read(&store.manifest).unwrap()).unwrap();
        assert_eq!(recovered.project, candidate);
        assert!(store.receipt(&id).unwrap().unwrap().committed);
        let next = uuid::Uuid::new_v4().to_string();
        let mut invalid = candidate.clone();
        invalid.video_adjustments.brightness = 30;
        let base = store
            .fingerprint(&candidate, &AtomicBool::new(false), false)
            .unwrap()
            .0;
        let bytes = serde_json::to_vec(&CombinedProjectCache {
            source_path: "other recording".into(),
            source_len,
            source_modified_ms,
            project: invalid.clone(),
        })
        .unwrap();
        assert!(store
            .commit(
                &next,
                &candidate,
                &invalid,
                &base,
                "approval",
                bytes,
                &[],
                &AtomicBool::new(false),
                |_| Ok(())
            )
            .is_err());
        let unchanged: CombinedProjectCache =
            serde_json::from_slice(&std::fs::read(&store.manifest).unwrap()).unwrap();
        assert_eq!(unchanged.project, candidate);
    }

    #[test]
    fn receipt_finalize_failure_retains_committed_candidate_for_later_recovery() {
        let fixture = Fixture::new();
        let id = uuid::Uuid::new_v4().to_string();
        let (candidate, assets) = fixture.candidate(&id);
        let base = fixture
            .store
            .fingerprint(&fixture.original, &AtomicBool::new(false), false)
            .unwrap()
            .0;
        let receipt_path = fixture.store.id_path("receipt", &id).unwrap();
        assert!(fixture
            .store
            .commit(
                &id,
                &fixture.original,
                &candidate,
                &base,
                "approval",
                serde_json::to_vec(&candidate).unwrap(),
                &assets,
                &AtomicBool::new(false),
                |point| {
                    if point == EditorCommitBoundary::ManifestPublished {
                        std::fs::create_dir(&receipt_path).unwrap();
                    }
                    Ok(())
                }
            )
            .is_err());
        assert_eq!(fixture.read(), candidate);
        assert!(fixture.store.recover().is_err());
        assert!(fixture.store.id_path("pending", &id).unwrap().exists());
        std::fs::remove_dir(&receipt_path).unwrap();
        fixture.store.recover().unwrap();
        assert!(fixture.store.receipt(&id).unwrap().unwrap().committed);
        assert_eq!(fixture.read(), candidate);
    }

    #[test]
    fn trusted_origin_and_request_cancellation_are_isolated_from_other_requests() {
        for url in ["tauri://localhost/", "http://tauri.localhost/"] {
            assert!(editor_proposal_origin_allowed(
                &tauri::Url::parse(url).unwrap(),
                false
            ));
        }
        assert!(!editor_proposal_origin_allowed(
            &tauri::Url::parse("http://localhost:1420/").unwrap(),
            false
        ));
        assert!(editor_proposal_origin_allowed(
            &tauri::Url::parse("http://localhost:1420/").unwrap(),
            true
        ));
        for url in [
            "https://example.com/",
            "http://tauri.localhost.evil/",
            "http://user@tauri.localhost/",
            "http://localhost:9999/",
        ] {
            assert!(!editor_proposal_origin_allowed(
                &tauri::Url::parse(url).unwrap(),
                true
            ));
        }
        let state = AppState::default();
        let token = EditorRevision::fresh();
        let first = Arc::new(AtomicBool::new(false));
        let second = Arc::new(AtomicBool::new(false));
        state.22.lock().unwrap().insert(
            "first".into(),
            EditorPreparationRequest {
                cancel: first.clone(),
                started: false,
                revision: token.clone(),
                created: std::time::Instant::now(),
            },
        );
        state.22.lock().unwrap().insert(
            "second".into(),
            EditorPreparationRequest {
                cancel: second.clone(),
                started: false,
                revision: token,
                created: std::time::Instant::now(),
            },
        );
        state
            .22
            .lock()
            .unwrap()
            .get("first")
            .unwrap()
            .cancel
            .store(true, Ordering::Release);
        assert!(first.load(Ordering::Acquire));
        assert!(!second.load(Ordering::Acquire));
        invalidate_editor_proposals(&state);
        assert!(second.load(Ordering::Acquire));
    }

    #[test]
    fn orphan_staging_cleanup_and_receipt_retention_never_remove_published_assets() {
        let fixture = Fixture::new();
        let id = uuid::Uuid::new_v4().to_string();
        let stage = fixture.store.records.join(format!("stage-{id}-0.bin"));
        std::fs::write(&stage, b"orphan transaction staging").unwrap();
        for _ in 0..105 {
            let id = uuid::Uuid::new_v4().to_string();
            let receipt =
                EditorApplyReceipt::new(id.clone(), "test".into(), "approved".into(), false)
                    .unwrap();
            editor_atomic_write(
                &fixture.store.id_path("receipt", &id).unwrap(),
                &serde_json::to_vec(&receipt).unwrap(),
            )
            .unwrap();
        }
        fixture.store.recover().unwrap();
        assert!(!stage.exists());
        assert_eq!(
            std::fs::read_dir(&fixture.store.records)
                .unwrap()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("receipt-"))
                .count(),
            100
        );
        assert_eq!(
            std::fs::read(fixture.root.join("assets/screen.mp4")).unwrap(),
            b"immutable source data"
        );
    }

    #[cfg(windows)]
    #[test]
    fn readonly_manifest_permission_failure_preserves_original_and_recovers() {
        let fixture = Fixture::new();
        let id = uuid::Uuid::new_v4().to_string();
        let (candidate, assets) = fixture.candidate(&id);
        let base = fixture
            .store
            .fingerprint(&fixture.original, &AtomicBool::new(false), false)
            .unwrap()
            .0;
        let mut permissions = std::fs::metadata(&fixture.store.manifest)
            .unwrap()
            .permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&fixture.store.manifest, permissions).unwrap();
        let result = fixture.store.commit(
            &id,
            &fixture.original,
            &candidate,
            &base,
            "approval",
            serde_json::to_vec(&candidate).unwrap(),
            &assets,
            &AtomicBool::new(false),
            |_| Ok(()),
        );
        let mut permissions = std::fs::metadata(&fixture.store.manifest)
            .unwrap()
            .permissions();
        permissions.set_readonly(false);
        std::fs::set_permissions(&fixture.store.manifest, permissions).unwrap();
        assert!(result.is_err());
        fixture.store.recover().unwrap();
        assert_eq!(fixture.read(), fixture.original);
    }

    #[test]
    fn candidate_hash_binds_generated_bytes_and_receipt_corruption_is_rejected() {
        let fixture = Fixture::new();
        let id = uuid::Uuid::new_v4().to_string();
        let (candidate, mut assets) = fixture.candidate(&id);
        let base = fixture
            .store
            .fingerprint(&fixture.original, &AtomicBool::new(false), false)
            .unwrap()
            .0;
        let digest = |assets: &[EditorStagedAsset]| {
            editor_candidate_digest(
                &candidate,
                &base,
                assets
                    .iter()
                    .map(|a| (a.relative_path.as_str(), editor_digest(&a.bytes))),
            )
            .unwrap()
        };
        let before = digest(&assets);
        assets[0].bytes.push(1);
        assert_ne!(before, digest(&assets));
        let receipt = EditorApplyReceipt::new(id.clone(), before, "approval".into(), true).unwrap();
        let mut corrupted = receipt.clone();
        corrupted.committed = false;
        assert!(corrupted.verify().is_err());
        editor_atomic_write(
            &fixture.store.id_path("receipt", &id).unwrap(),
            &serde_json::to_vec(&corrupted).unwrap(),
        )
        .unwrap();
        assert!(fixture.store.receipt(&id).is_err());
        assert!(serde_json::from_str::<EditOperation>(
            r#"{"type":"set_video_adjustment","property":"brightness","value":10,"unknown":true}"#
        )
        .is_err());
    }

    #[cfg(windows)]
    #[test]
    fn windows_store_lock_and_sealed_inputs_block_other_writers() {
        let fixture = Fixture::new();
        let lease = fixture.store.lock().unwrap();
        assert!(fixture.store.lock().is_err());
        drop(lease);
        let (_, handles) = fixture
            .store
            .fingerprint(&fixture.original, &AtomicBool::new(false), true)
            .unwrap();
        assert!(OpenOptions::new()
            .write(true)
            .open(fixture.root.join("assets/screen.mp4"))
            .is_err());
        drop(handles);
        assert!(OpenOptions::new()
            .write(true)
            .open(fixture.root.join("assets/screen.mp4"))
            .is_ok());
    }

    #[test]
    #[ignore = "child helper, invoked by process_crashes_recover_at_every_boundary"]
    fn crash_child() {
        let root = PathBuf::from(std::env::var("KELIOS_TX_CRASH_ROOT").unwrap());
        let point = std::env::var("KELIOS_TX_CRASH_POINT").unwrap();
        let fixture = Fixture::at(root);
        let id = "11111111-1111-4111-8111-111111111111";
        let (candidate, assets) = fixture.candidate(id);
        let base = fixture
            .store
            .fingerprint(&fixture.original, &AtomicBool::new(false), false)
            .unwrap()
            .0;
        fixture
            .store
            .commit(
                id,
                &fixture.original,
                &candidate,
                &base,
                "approval",
                serde_json::to_vec(&candidate).unwrap(),
                &assets,
                &AtomicBool::new(false),
                |boundary| {
                    if format!("{boundary:?}") == point {
                        std::process::exit(73);
                    }
                    Ok(())
                },
            )
            .unwrap();
        panic!("child did not reach crash point");
    }

    #[test]
    fn process_crashes_recover_at_every_boundary() {
        for point in [
            EditorCommitBoundary::Staged,
            EditorCommitBoundary::Journaled,
            EditorCommitBoundary::AssetPublished,
            EditorCommitBoundary::BeforeManifest,
            EditorCommitBoundary::ManifestPublished,
            EditorCommitBoundary::ReceiptPublished,
        ] {
            let fixture = Fixture::new();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "editor_transaction_tests::crash_child",
                    "--ignored",
                    "--nocapture",
                ])
                .env("KELIOS_TX_CRASH_ROOT", &fixture.root)
                .env("KELIOS_TX_CRASH_POINT", format!("{point:?}"))
                .output()
                .unwrap();
            assert_eq!(
                status.status.code(),
                Some(73),
                "{}",
                String::from_utf8_lossy(&status.stderr)
            );
            fixture.store.recover().unwrap();
            let expected = matches!(
                point,
                EditorCommitBoundary::ManifestPublished | EditorCommitBoundary::ReceiptPublished
            );
            assert_eq!(
                fixture.read().assets.len() > fixture.original.assets.len(),
                expected
            );
            let id = "11111111-1111-4111-8111-111111111111";
            if let Some(receipt) = fixture.store.receipt(id).unwrap() {
                assert_eq!(receipt.committed, expected);
            }
        }
    }
}
