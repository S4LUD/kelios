use super::*;

/// Per-request evidence and immutable preset snapshots. Never shared between
/// projects, revisions or separate assistant turns.
#[derive(Default)]
pub(super) struct CreatorContext {
    pub(super) caption_syncs: BTreeMap<String, (String, Vec<kelios_project::TranscriptWord>)>,
    pub(super) root: Option<PathBuf>,
    pub(super) presets: BTreeMap<String, kelios_project::BrandPreset>,
    pub(super) applied_presets: BTreeMap<String, kelios_project::BrandPreset>,
    pub(super) candidates: BTreeMap<String, kelios_project::CleanupCandidate>,
    pub(super) effects: BTreeMap<String, serde_json::Value>,
    loaded: bool,
    scans: BTreeMap<(String, String), Vec<kelios_project::CleanupCandidate>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tool(name: &str, arguments: serde_json::Value) -> ai_connection::planner::ToolCall {
        ai_connection::planner::ToolCall {
            name: name.into(),
            arguments,
        }
    }
    fn quiet_wav(seconds: u32) -> Vec<u8> {
        let size = seconds * 16000 * 2;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(size + 36).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&16000u32.to_le_bytes());
        bytes.extend_from_slice(&32000u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&size.to_le_bytes());
        bytes.resize(size as usize + 44, 0);
        bytes
    }
    #[test]
    fn cleanup_uses_real_audio_and_proposes_linked_cuts_without_modifying_sources_or_holds() {
        let root = tempfile::tempdir().unwrap();
        let original_audio = quiet_wav(4);
        std::fs::write(root.path().join("voice.wav"), &original_audio).unwrap();
        let mut project = ProjectManifest::new("cleanup", 4.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.add_recording_track(TrackKind::Microphone, "voice.wav");
        let original = project.clone();
        let cancel = AtomicBool::new(false);
        let mut context = CreatorContext::default();
        let args = kelios_ai_contract::CleanupScan {
            track: kelios_ai_contract::Entity("track-microphone".into()),
            mode: "quiet_gaps".into(),
            offset: 0,
            limit: 5,
        };
        let scan = context.scan(&project, root.path(), &args, &cancel).unwrap();
        let items = scan["items"].as_array().unwrap();
        assert!(!items.is_empty());
        for item in items {
            assert!(
                item["start_ticks"]
                    .as_str()
                    .unwrap()
                    .parse::<u64>()
                    .unwrap()
                    >= 200_000
            );
            assert!(item["end_ticks"].as_str().unwrap().parse::<u64>().unwrap() <= 3_800_001);
            assert_eq!(item["default_cleanup"], true);
        }
        let calls = vec![EditorAiToolCall {
            name: "remove_cleanup_candidates".into(),
            arguments: serde_json::json!({"candidates":items.iter().map(|v|v["id"].clone()).collect::<Vec<_>>()}),
        }];
        let steps =
            editor_ai_steps_with_context(calls, &project, &Default::default(), &context).unwrap();
        let (candidate, _) = compile_editor_steps(
            &project,
            &steps,
            "cleanup-test",
            "generated",
            |_| panic!("No generated assets"),
            &cancel,
        )
        .unwrap();
        assert!(candidate.duration_ticks < project.duration_ticks);
        assert_eq!(project, original);
        for track in &candidate.tracks {
            assert_eq!(track.clips.iter().map(|clip|clip.duration_ticks).sum::<u64>(),candidate.duration_ticks);
            assert_eq!(track.clips.iter().map(|clip|clip.timeline_start_ticks+clip.duration_ticks).max(),Some(candidate.duration_ticks));
        }
        assert_eq!(
            std::fs::read(root.path().join("voice.wav")).unwrap(),
            original_audio
        );
        let mut overlapping = original.clone();
        let mut other = overlapping
            .tracks
            .iter()
            .find(|t| t.kind == TrackKind::Microphone)
            .unwrap()
            .clone();
        other.id = "other-voice".into();
        other.clips[0].id = "other-voice-clip".into();
        overlapping.tracks.push(other);
        assert_eq!(
            CreatorContext::default()
                .scan(&overlapping, root.path(), &args, &cancel)
                .unwrap()["total"],
            0,
            "Do not cut another voice track while cleaning this one"
        );
        assert!(
            editor_ai_steps_with_context(
                vec![EditorAiToolCall {
                    name: "remove_cleanup_candidates".into(),
                    arguments: serde_json::json!({"candidates":["invented"]})
                }],
                &project,
                &Default::default(),
                &context
            )
            .is_err()
        );
        project
            .apply_edit(EditOperation::SetTimelinePause {
                pause: kelios_project::TimelinePause {
                    id: "hold".into(),
                    at_ticks: 2_000_000,
                    duration_ticks: 1_000_000,
                },
            })
            .unwrap();
        let mut fresh = CreatorContext::default();
        let protected = fresh.scan(&project, root.path(), &args, &cancel).unwrap();
        assert_eq!(
            protected["total"], 0,
            "Explicit timeline holds must survive cleanup"
        );
        assert!(
            fresh
                .scan(&project, root.path(), &args, &AtomicBool::new(true))
                .is_err()
        );
    }
    #[test]
    fn saved_styles_are_atomic_idempotent_and_apply_through_normal_proposals() {
        let root = tempfile::tempdir().unwrap();
        let mut context = CreatorContext {
            root: Some(root.path().join("styles")),
            ..Default::default()
        };
        let mut styled = ProjectManifest::new("style", 5.0, 30);
        styled.output_canvas.aspect = kelios_project::OutputAspect::Portrait;
        styled.caption_style = kelios_project::CaptionStyle::Outline;
        let cancel = AtomicBool::new(false);
        let save = tool(
            "save_style_preset",
            serde_json::json!({"name":"My channel","quality":"standard"}),
        );
        let saved = context.write(&save, &styled, &cancel).unwrap();
        let id = saved["id"].as_str().unwrap().to_owned();
        assert_eq!(context.write(&save, &styled, &cancel).unwrap(), saved);
        assert_eq!(
            std::fs::read_dir(root.path().join("styles"))
                .unwrap()
                .count(),
            1
        );
        let listing = context
            .list(
                &kelios_ai_contract::Page {
                    offset: 0,
                    limit: 5,
                },
                &cancel,
            )
            .unwrap();
        assert_eq!(listing["items"][0]["name"], "My channel");
        let original = ProjectManifest::new("target", 5.0, 30);
        let calls = vec![EditorAiToolCall {
            name: "apply_style_preset".into(),
            arguments: serde_json::json!({"id":id}),
        }];
        let steps =
            editor_ai_steps_with_context(calls, &original, &Default::default(), &context).unwrap();
        let (preview, _) = compile_editor_steps(
            &original,
            &steps,
            "style-test",
            "generated",
            |_| panic!("No generated assets"),
            &cancel,
        )
        .unwrap();
        assert_eq!(preview.output_canvas, styled.output_canvas);
        assert_eq!(preview.caption_style, styled.caption_style);
        assert_eq!(preview.duration_ticks, original.duration_ticks);
        assert_eq!(preview.assets, original.assets);
        assert_ne!(original.output_canvas, styled.output_canvas);
        let deletion = tool("delete_style_preset", serde_json::json!({"id":id}));
        assert!(
            context
                .write(&deletion, &original, &AtomicBool::new(true))
                .is_err()
        );
        assert_eq!(
            context.write(&deletion, &original, &cancel).unwrap()["preset_deleted"],
            true
        );
        assert_eq!(
            context.write(&deletion, &original, &cancel).unwrap()["preset_deleted"],
            true
        );
        assert!(context.presets.is_empty());
        assert_eq!(
            std::fs::read_dir(root.path().join("styles"))
                .unwrap()
                .count(),
            0
        );
        assert!(
            context
                .write(
                    &tool(
                        "delete_style_preset",
                        serde_json::json!({"id":"../outside"})
                    ),
                    &original,
                    &cancel
                )
                .is_err()
        );
    }
}

impl CreatorContext {
    fn directory(&self, create: bool) -> Result<PathBuf, String> {
        let root = self
            .root
            .as_ref()
            .ok_or("Style preset storage is unavailable.")?;
        if create {
            std::fs::create_dir_all(root)
                .map_err(|_| "Could not create the style preset folder.")?;
        }
        let metadata =
            std::fs::symlink_metadata(root).map_err(|_| "Style preset folder is unavailable.")?;
        if editor_is_link(&metadata) || !metadata.is_dir() {
            return Err("Invalid style preset folder.".into());
        }
        root.canonicalize()
            .map_err(|_| "Style preset folder is unavailable.".into())
    }
    pub(super) fn load(&mut self, cancel: &AtomicBool) -> Result<(), String> {
        if cancel.load(Ordering::Acquire) {
            return Err("Canceled.".into());
        }
        if self.loaded {
            return Ok(());
        }
        if cancel.load(Ordering::Acquire) {
            return Err("Canceled.".into());
        }
        if self.root.as_ref().is_some_and(|p| !p.exists()) {
            self.loaded = true;
            return Ok(());
        }
        let root = self.directory(false)?;
        let entries = std::fs::read_dir(root).map_err(|_| "Could not read style presets.")?;
        let mut presets = BTreeMap::new();
        for entry in entries {
            if cancel.load(Ordering::Acquire) {
                return Err("Canceled.".into());
            }
            let path = entry
                .map_err(|_| "Could not read style preset entry.")?
                .path();
            if path.extension().and_then(|v| v.to_str()) != Some("json") {
                continue;
            }
            let Some(id) = path
                .file_stem()
                .and_then(|v| v.to_str())
                .filter(|id| uuid::Uuid::parse_str(id).is_ok())
            else {
                continue;
            };
            let Ok(stored) = read_creator_preset(&path) else {
                continue;
            };
            if stored.id != id {
                continue;
            }
            if presets.len() >= 256 {
                return Err("Too many style presets to load in one request.".into());
            }
            presets.insert(id.to_owned(), stored.preset);
        }
        self.presets = presets;
        self.loaded = true;
        Ok(())
    }
    pub(super) fn list(
        &mut self,
        page: &kelios_ai_contract::Page,
        cancel: &AtomicBool,
    ) -> Result<serde_json::Value, String> {
        self.load(cancel)?;
        let mut items = self.presets.iter().collect::<Vec<_>>();
        items.sort_by(|a, b| a.1.name.cmp(&b.1.name).then(a.0.cmp(b.0)));
        Ok(
            serde_json::json!({"total":items.len(),"offset":page.offset,"items":items.into_iter().skip(page.offset).take(page.limit).map(|(id,p)|serde_json::json!({"id":id,"name":p.name,"canvas":p.canvas,"caption_style":p.caption_style,"cursor_size_percent":p.cursor_size_percent,"camera_mask":p.camera_mask,"camera_composition":p.camera_composition,"export_quality":p.export_quality})).collect::<Vec<_>>()}),
        )
    }
    pub(super) fn scan(
        &mut self,
        project: &ProjectManifest,
        root: &Path,
        args: &kelios_ai_contract::CleanupScan,
        cancel: &AtomicBool,
    ) -> Result<serde_json::Value, String> {
        if cancel.load(Ordering::Acquire) {
            return Err("Cleanup canceled.".into());
        }
        let key = (args.track.0.clone(), args.mode.clone());
        if !self.scans.contains_key(&key) {
            let track = project
                .tracks
                .iter()
                .find(|t| {
                    t.id == args.track.0
                        && matches!(
                            t.kind,
                            TrackKind::Microphone | TrackKind::Audio | TrackKind::GeneratedVoice
                        )
                })
                .ok_or("Choose a spoken-audio track from get_tracks for cleanup.")?;
            let mut found = Vec::new();
            if args.mode != "quiet_gaps" {
                // A transcript from a different audio track is not evidence
                // about this voice. Gaps in transcripts are never silence cuts.
                for transcript in project
                    .transcripts
                    .iter()
                    .filter(|t| t.source_track_id.as_deref() == Some(track.id.as_str()))
                {
                    let mut view = project.clone();
                    view.transcripts = vec![transcript.clone()];
                    for mut candidate in kelios_project::cleanup_candidates(&view)
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|c| c.id.starts_with("repeat-"))
                    {
                        candidate.id = format!("{}-{}", track.id, candidate.id);
                        found.push(candidate);
                    }
                }
            }
            if args.mode != "repeated_phrases" {
                let started = std::time::Instant::now();
                for chunk in kelios_project::caption_chunks(project, &track.id)? {
                    if cancel.load(Ordering::Acquire) || started.elapsed().as_secs() >= 60 {
                        return Err("Cleanup analysis canceled or exceeded its time budget.".into());
                    }
                    let asset = project
                        .assets
                        .iter()
                        .find(|a| a.id == chunk.clip.asset_id)
                        .ok_or("Audio asset is unavailable.")?;
                    let path = editor_scoped_path(root, &asset.relative_path, false)
                        .map_err(|_| "Audio asset is unavailable or outside the project.")?;
                    let ticks = f64::from(project.timebase.ticks_per_second);
                    let wav = kelios_encode::extract_analysis_audio_wav(
                        &path,
                        chunk.start as f64 / ticks,
                        (chunk.end - chunk.start) as f64 / ticks,
                        cancel,
                    )
                    .map_err(|_| "Could not decode the requested audio for cleanup.")?;
                    for (a, b) in kelios_audio::quiet_voice_ranges(&wav, cancel)
                        .map_err(|_| "Local voice-activity analysis failed.")?
                    {
                        let a = chunk.start + (a * ticks).round() as u64;
                        let b = (chunk.start + (b * ticks).round() as u64).min(chunk.end);
                        let start = chunk.clip.timeline_start_ticks
                            + chunk.clip.timeline_offset_at(
                                a.saturating_sub(chunk.clip.source_start_ticks),
                            );
                        let end = chunk.clip.timeline_start_ticks
                            + chunk.clip.timeline_offset_at(
                                b.saturating_sub(chunk.clip.source_start_ticks),
                            );
                        let overlaps_other_voice = project
                            .tracks
                            .iter()
                            .filter(|other| other.id != track.id && !other.muted)
                            .filter(|other| {
                                matches!(
                                    other.kind,
                                    TrackKind::Microphone | TrackKind::GeneratedVoice
                                ) || project.transcripts.iter().any(|t| {
                                    t.source_track_id.as_deref() == Some(other.id.as_str())
                                })
                            })
                            .flat_map(|other| &other.clips)
                            .any(|clip| {
                                !clip.audio.muted
                                    && clip.audio.gain_milli > 0
                                    && clip.timeline_start_ticks < end
                                    && clip
                                        .timeline_start_ticks
                                        .saturating_add(clip.duration_ticks)
                                        > start
                            });
                        if end > start
                            && !overlaps_other_voice
                            && !project
                                .timeline_pauses
                                .iter()
                                .any(|p| p.at_ticks >= start && p.at_ticks <= end)
                        {
                            found.push(kelios_project::CleanupCandidate {id:format!("quiet-{}-{start}-{end}",track.id),start_ticks:start,end_ticks:end,
                                text:"Long quiet gap".into(),reason:"Local RNNoise speech probability below 0.15 and RMS below 0.005 for at least 1.4 seconds; retains 200ms margins. May be an intentional recorded pause.".into()});
                        }
                    }
                    if found.len() > 2000 {
                        return Err("Cleanup result exceeds the per-request evidence limit.".into());
                    }
                }
            }
            if cancel.load(Ordering::Acquire) {
                return Err("Cleanup canceled.".into());
            }
            found.sort_by_key(|c| (c.start_ticks, c.end_ticks));
            found.dedup_by(|a, b| a.id == b.id);
            if self.candidates.len().saturating_add(found.len()) > 4000 {
                return Err("Cleanup evidence budget reached; narrow the request.".into());
            }
            for candidate in &found {
                self.candidates
                    .insert(candidate.id.clone(), candidate.clone());
            }
            self.scans.insert(key.clone(), found);
        }
        let found = &self.scans[&key];
        Ok(
            serde_json::json!({"total":found.len(),"offset":args.offset,"track":args.track.0,"clock":"base_timeline","items":found.iter().skip(args.offset).take(args.limit).map(|c|serde_json::json!({"id":c.id,"start_ticks":c.start_ticks.to_string(),"end_ticks":c.end_ticks.to_string(),"text":c.text,"reason":c.reason,"kind":if c.id.starts_with("quiet-"){"quiet_gap"}else{"transcript_repetition"},"default_cleanup":c.id.starts_with("quiet-")})).collect::<Vec<_>>(),"limitations":"Local speech-likelihood/amplitude and stored transcript evidence, not verified mistakes or intent. Explicit timeline holds are preserved. Default cleanup uses only long quiet gaps; repetitions require an explicit user request."}),
        )
    }
    pub(super) fn write(
        &mut self,
        call: &ai_connection::planner::ToolCall,
        project: &ProjectManifest,
        cancel: &AtomicBool,
    ) -> Result<serde_json::Value, String> {
        let key = format!("{}:{}", call.name, call.arguments);
        if let Some(done) = self.effects.get(&key) {
            return Ok(done.clone());
        }
        if cancel.load(Ordering::Acquire) {
            return Err("Preset action canceled.".into());
        }
        let result = match kelios_ai_contract::validate_call(&call.name, call.arguments.clone())? {
            kelios_ai_contract::ValidatedCall::StyleSave(args) => {
                let preset = kelios_project::BrandPreset::capture(
                    args.name.trim().into(),
                    project,
                    args.quality,
                )?;
                self.load(cancel)?;
                if self.presets.len() >= 256 {
                    return Err("Style preset storage limit reached.".into());
                }
                let id = uuid::Uuid::new_v4().to_string();
                let root = self.directory(true)?;
                let path = root.join(format!("{id}.json"));
                let bytes = serde_json::to_vec(&StoredBrandPreset {
                    id: id.clone(),
                    preset: preset.clone(),
                })
                .map_err(|_| "Could not encode style preset.")?;
                editor_atomic_write(&path, &bytes).map_err(|_| "Could not save style preset.")?;
                self.presets.insert(id.clone(), preset);
                serde_json::json!({"preset_saved":true,"id":id,"project_changed":false})
            }
            kelios_ai_contract::ValidatedCall::StyleDelete(args) => {
                self.load(cancel)?;
                let expected = self
                    .presets
                    .get(&args.id.0)
                    .ok_or("Read the saved preset before deleting it.")?;
                let id = uuid::Uuid::parse_str(&args.id.0).map_err(|_| "Invalid preset id.")?;
                let path = self.directory(false)?.join(format!("{id}.json"));
                let stored = read_creator_preset(&path)?;
                if &stored.preset != expected || stored.id != args.id.0 {
                    return Err("Style preset changed; request it again before deleting.".into());
                }
                std::fs::remove_file(path).map_err(|_| "Could not delete style preset.")?;
                self.presets.remove(&args.id.0);
                serde_json::json!({"preset_deleted":true,"id":args.id.0,"project_changed":false})
            }
            _ => return Err("Not a preset storage action.".into()),
        };
        self.effects.insert(key, result.clone());
        Ok(result)
    }
}
