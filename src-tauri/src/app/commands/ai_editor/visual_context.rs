use super::*;
use base64::Engine;
use kelios_project::TimelineClip;

pub(super) const MAX_VISUAL_IMAGES: usize = 8;
const MAX_VISUAL_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct VisualScope {
    asset: String,
    kind: AssetKind,
    clip: Option<TimelineClip>,
    start: u64,
    end: u64,
}
impl VisualScope {
    pub(super) fn focused(
        project: &ProjectManifest,
        selected: Option<&str>,
        asset: Option<&str>,
        at: u64,
    ) -> Option<Self> {
        if let Some(asset) = asset.and_then(|id| {
            project
                .assets
                .iter()
                .find(|a| a.id == id && matches!(a.kind, AssetKind::Image | AssetKind::Video))
        }) {
            return Some(Self {
                asset: asset.id.clone(),
                kind: asset.kind,
                clip: None,
                start: 0,
                end: asset.duration_ticks,
            });
        }
        let caption = selected
            .and_then(|id| id.strip_prefix("caption-segment:"))
            .and_then(|id| {
                project
                    .transcripts
                    .iter()
                    .flat_map(|t| &t.segments)
                    .find(|s| s.id == id)
            });
        let at = caption.map_or(at, |s| s.start_ticks);
        let visual = |clip: &&TimelineClip| {
            project.assets.iter().any(|a| {
                a.id == clip.asset_id && matches!(a.kind, AssetKind::Video | AssetKind::Image)
            })
        };
        let selected_clip = selected.and_then(|id| {
            project
                .tracks
                .iter()
                .flat_map(|t| &t.clips)
                .find(|c| c.id == id)
                .filter(visual)
        });
        let clip = selected_clip.or_else(|| {
            project
                .tracks
                .iter()
                .filter(|t| t.kind == TrackKind::Screen)
                .flat_map(|t| &t.clips)
                .filter(visual)
                .find(|c| {
                    at >= c.timeline_start_ticks
                        && at < c.timeline_start_ticks.saturating_add(c.duration_ticks)
                })
        })?;
        let asset = project.assets.iter().find(|a| a.id == clip.asset_id)?;
        let mut start = clip.timeline_start_ticks;
        let mut end = start.saturating_add(clip.duration_ticks);
        if let Some(caption) = caption {
            start = start.max(caption.start_ticks);
            end = end.min(caption.end_ticks);
        }
        (start < end).then(|| Self {
            asset: asset.id.clone(),
            kind: asset.kind,
            clip: Some(clip.clone()),
            start,
            end,
        })
    }
    fn requested(
        project: &ProjectManifest,
        args: &kelios_ai_contract::VisualRead,
        focus: Option<&Self>,
    ) -> Result<Self, String> {
        if let Some(id) = args.clip.as_ref() {
            let clip = project
                .tracks
                .iter()
                .flat_map(|t| &t.clips)
                .find(|c| c.id == id.0)
                .ok_or("Requested project clip is unavailable.")?;
            let asset = project
                .assets
                .iter()
                .find(|a| {
                    a.id == clip.asset_id && matches!(a.kind, AssetKind::Video | AssetKind::Image)
                })
                .ok_or("Requested clip has no visual media.")?;
            if args.asset.as_ref().is_some_and(|a| a.0 != asset.id) {
                return Err("Clip and asset do not match.".into());
            }
            return Ok(Self {
                asset: asset.id.clone(),
                kind: asset.kind,
                clip: Some(clip.clone()),
                start: clip.timeline_start_ticks,
                end: clip
                    .timeline_start_ticks
                    .saturating_add(clip.duration_ticks),
            });
        }
        if let Some(id) = args.asset.as_ref() {
            let asset = project
                .assets
                .iter()
                .find(|a| a.id == id.0 && matches!(a.kind, AssetKind::Video | AssetKind::Image))
                .ok_or("Requested project image/video is unavailable.")?;
            return Ok(Self {
                asset: asset.id.clone(),
                kind: asset.kind,
                clip: None,
                start: 0,
                end: asset.duration_ticks,
            });
        }
        focus.cloned().ok_or_else(|| {
            "Specify the project clip or asset to inspect using get_clips/get_assets.".into()
        })
    }
    fn key(&self, frame: &str) -> String {
        format!(
            "{}:{}:{frame}",
            self.asset,
            self.clip.as_ref().map_or("source", |c| c.id.as_str())
        )
    }
    pub(super) fn summary(&self) -> serde_json::Value {
        serde_json::json!({"asset":self.asset,"clip":self.clip.as_ref().map(|c|&c.id),"kind":self.kind,
            "clock":if self.clip.is_some(){"base_timeline"}else{"asset_source"},
            "start":self.start.to_string(),"end":self.end.to_string(),
            "source_only":true,"maximum_images_per_message":MAX_VISUAL_IMAGES,
            "limitations":"Focus hint only, not an access restriction. Any registered project visual is available on demand by clip/asset ID. Original source pixels, not the edited composition, desktop or audio."})
    }
}

#[derive(Default, Clone)]
pub(super) struct VisualReader {
    pub(super) scope: Option<VisualScope>,
    sent: usize,
    bytes: usize,
    cache: BTreeMap<String, serde_json::Value>,
}
impl VisualReader {
    pub(super) fn new(scope: Option<VisualScope>, existing_images: &[serde_json::Value]) -> Self {
        let bytes = existing_images
            .iter()
            .filter_map(|v| v["image_url"]["url"].as_str())
            .map(|v| v.len() * 3 / 4)
            .sum();
        Self {
            scope,
            sent: existing_images.len(),
            bytes,
            cache: Default::default(),
        }
    }
    pub(super) fn reserve_existing(&mut self, images: &[serde_json::Value]) {
        self.sent = images.len();
        self.bytes = images
            .iter()
            .filter_map(|v| v["image_url"]["url"].as_str())
            .map(|v| v.len() * 3 / 4)
            .sum();
    }
    pub(super) fn inspect(
        &mut self,
        args: kelios_ai_contract::VisualRead,
        project: &ProjectManifest,
        root: &Path,
        cancel: &AtomicBool,
    ) -> Result<serde_json::Value, String> {
        if cancel.load(Ordering::Acquire) {
            return Err("Visual inspection was canceled.".into());
        }
        let scope = VisualScope::requested(project, &args, self.scope.as_ref())?;
        let asset = project
            .assets
            .iter()
            .find(|a| a.id == scope.asset)
            .ok_or("Visual item changed. Send a new request.")?;
        let path = editor_scoped_path(root, &asset.relative_path, false)
            .map_err(|_| "Visual asset is unavailable or outside the project.")?;
        let mut output = Vec::new();
        let mut additions: Vec<(String, serde_json::Value, &'static str, Vec<u8>)> = Vec::new();
        if scope.kind == AssetKind::Image {
            if !args.frames.is_empty() || args.start.is_some() || args.end.is_some() {
                return Err(
                    "A still image has no frame timestamps. Use frames [] and omit start/end."
                        .into(),
                );
            }
            if let Some(known) = self.cache.get(&scope.key("image")) {
                output.push(known.clone());
            } else {
                if self.sent >= MAX_VISUAL_IMAGES {
                    return Err("Eight images/frames are already in this message. Start a new message for another view.".into());
                }
                let preview = kelios_encode::extract_local_image(&path, cancel).map_err(
                    |_| "The selected image could not be decoded within the preview limits.",
                )?;
                let meta = serde_json::json!({"kind":"image","asset":scope.asset,"clip":scope.clip.as_ref().map(|c|&c.id),"source_only":true});
                additions.push((scope.key("image"), meta, preview.mime_type, preview.bytes));
            }
        } else {
            let start = args
                .start
                .as_ref()
                .ok_or("Choose an exact video start time.")?
                .value()?;
            let end = args
                .end
                .as_ref()
                .ok_or("Choose an exact video end time.")?
                .value()?;
            if start >= end || start < scope.start || end > scope.end {
                return Err("Requested frames must stay inside the requested clip/asset and one explicit [start,end) interval.".into());
            }
            let source_at = |at: u64| {
                scope.clip.as_ref().map_or(at, |c| {
                    c.source_start_ticks.saturating_add(
                        c.source_offset_at(at.saturating_sub(c.timeline_start_ticks)),
                    )
                })
            };
            let a = source_at(start);
            let b = source_at(end);
            let ticks = f64::from(project.timebase.ticks_per_second);
            if b <= a
                || b.saturating_sub(a) > u64::from(project.timebase.ticks_per_second) * 120
                || b > asset.duration_ticks
            {
                return Err("Choose up to 120 seconds of the selected clip's source footage per inspection.".into());
            }
            let mut requested = args
                .frames
                .iter()
                .map(|v| v.value())
                .collect::<Result<Vec<_>, _>>()?;
            if requested.is_empty()
                || requested.len() > MAX_VISUAL_IMAGES
                || requested.iter().any(|t| *t < start || *t >= end)
            {
                return Err(
                    "Specify 1–8 exact frame timestamps inside the requested interval.".into(),
                );
            }
            requested.sort_unstable();
            requested.dedup();
            let missing = requested
                .iter()
                .filter(|at| !self.cache.contains_key(&scope.key(&at.to_string())))
                .copied()
                .collect::<Vec<_>>();
            if self.sent + missing.len() > MAX_VISUAL_IMAGES {
                return Err("This message would exceed eight visual frames. Use fewer frames or send a new message.".into());
            }
            if !missing.is_empty() {
                let times = missing
                    .iter()
                    .map(|at| source_at(*at) as f64 / ticks)
                    .collect::<Vec<_>>();
                let frames=kelios_encode::extract_local_frames(&path,a as f64/ticks,(b-a) as f64/ticks,&times,cancel)
                    .map_err(|_|"Could not decode the exact requested video interval. Use frame-aligned times or a slightly wider interval.")?;
                for (at, frame) in missing.into_iter().zip(frames) {
                    let source = (frame.decoded_source_seconds * ticks).round() as u64;
                    let decoded = scope.clip.as_ref().map_or(source, |c| {
                        c.timeline_start_ticks.saturating_add(
                            c.timeline_offset_at(source.saturating_sub(c.source_start_ticks)),
                        )
                    });
                    if decoded < start || decoded >= end {
                        return Err("A decoded frame fell outside the requested timeline interval; no images were sent.".into());
                    }
                    let meta = serde_json::json!({"kind":"video_frame","asset":scope.asset,"clip":scope.clip.as_ref().map(|c|&c.id),"clock":if scope.clip.is_some(){"base_timeline"}else{"asset_source"},"requested_ticks":at.to_string(),"decoded_ticks":decoded.to_string(),"source_ticks":source.to_string(),"source_only":true});
                    additions.push((scope.key(&at.to_string()), meta, "image/jpeg", frame.jpeg));
                }
            }
            for at in requested {
                if let Some(known) = self.cache.get(&scope.key(&at.to_string())) {
                    output.push(known.clone());
                }
            }
        }
        let bytes = additions.iter().map(|v| v.3.len()).sum::<usize>();
        if self.bytes.saturating_add(bytes) > MAX_VISUAL_BYTES {
            return Err(
                "Visual preview byte budget reached. Request fewer frames in a new message.".into(),
            );
        }
        if cancel.load(Ordering::Acquire) {
            return Err("Visual inspection was canceled.".into());
        }
        let mut images = Vec::new();
        for (key, mut meta, mime, bytes) in additions {
            self.sent += 1;
            meta["image_index"] = serde_json::json!(self.sent);
            images.push(serde_json::json!({"metadata":meta,"data_url":format!("data:{mime};base64,{}",base64::engine::general_purpose::STANDARD.encode(bytes))}));
            self.cache.insert(key, meta.clone());
            output.push(meta);
        }
        self.bytes += bytes;
        output.sort_by_key(|v| v["image_index"].as_u64().unwrap_or(0));
        Ok(
            serde_json::json!({"visuals":output,"new_images":images.len(),"remaining_images":MAX_VISUAL_IMAGES.saturating_sub(self.sent),"source_only":true,"limitations":"Only requested source images/frames were inspected. This is not continuous video, audio, the rendered composite or the desktop.","_kelios_visual_images":images}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kelios_ai_contract::{Entity, Ticks, VisualRead};
    fn request(
        clip: Option<&str>,
        asset: Option<&str>,
        start: Option<u64>,
        end: Option<u64>,
        frames: &[u64],
    ) -> VisualRead {
        VisualRead {
            clip: clip.map(|v| Entity(v.into())),
            asset: asset.map(|v| Entity(v.into())),
            start: start.map(|v| Ticks(v.to_string())),
            end: end.map(|v| Ticks(v.to_string())),
            frames: frames.iter().map(|v| Ticks(v.to_string())).collect(),
        }
    }
    #[test]
    fn focus_is_optional_and_requested_targets_are_project_bound() {
        let mut project = ProjectManifest::new("private name", 8.0, 30);
        project.add_recording_track(TrackKind::Screen, "private-screen.mp4");
        project.add_recording_track(TrackKind::Camera, "private-camera.mp4");
        project.transcripts.push(TranscriptTrack {
            id: "t".into(),
            language: "en".into(),
            source_track_id: None,
            segments: vec![TranscriptSegment {
                id: "caption".into(),
                start_ticks: 2_000_000,
                end_ticks: 3_000_000,
                linked_media: false,
                words: vec![],
            }],
        });
        let scope =
            VisualScope::focused(&project, Some("caption-segment:caption"), None, 0).unwrap();
        assert_eq!((scope.start, scope.end), (2_000_000, 3_000_000));
        assert_eq!(scope.clip.as_ref().unwrap().id, "clip-screen");
        let summary = scope.summary().to_string();
        assert!(!summary.contains("private"));
        assert_eq!(
            VisualScope::focused(&project, Some("clip-camera"), None, 0)
                .unwrap()
                .clip
                .unwrap()
                .id,
            "clip-camera"
        );
        assert!(VisualScope::focused(&project, None, None, 8_000_000).is_none());
        let camera = request(
            Some("clip-camera"),
            None,
            Some(2_000_000),
            Some(3_000_000),
            &[2_000_000],
        );
        assert_eq!(
            VisualScope::requested(&project, &camera, Some(&scope))
                .unwrap()
                .clip
                .unwrap()
                .id,
            "clip-camera"
        );
        assert_eq!(
            VisualScope::requested(
                &project,
                &request(Some("clip-screen"), None, None, None, &[]),
                None
            )
            .unwrap()
            .clip
            .unwrap()
            .id,
            "clip-screen"
        );
        assert!(
            VisualScope::requested(
                &project,
                &request(Some("outside-project"), None, None, None, &[]),
                None
            )
            .is_err()
        );
    }

    #[test]
    fn still_image_is_read_only_on_request_and_reused_with_shared_budget() {
        let root = tempfile::tempdir().unwrap();
        let mut project = ProjectManifest::new("image", 5.0, 30);
        project.add_recording_track(TrackKind::Screen, "image.svg");
        let asset = &mut project.assets[0];
        asset.kind = AssetKind::Image;
        let id = asset.id.clone();
        let scope = VisualScope::focused(&project, None, Some(&id), 0).unwrap();
        let mut reader = VisualReader::new(Some(scope), &[]);
        assert_eq!(reader.sent, 0);
        assert!(reader.cache.is_empty()); // No decode at Send.
        let cancel = AtomicBool::new(false);
        std::fs::write(root.path().join("image.svg"),r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><rect width="200" height="100" fill="#27a"/></svg>"##).unwrap();
        let result = reader
            .inspect(
                request(None, Some(&id), None, None, &[]),
                &project,
                root.path(),
                &cancel,
            )
            .unwrap();
        assert_eq!(result["new_images"], 1);
        assert_eq!(result["remaining_images"], 7);
        assert!(
            result["_kelios_visual_images"][0]["data_url"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
        assert!(!result["visuals"].to_string().contains("image.svg"));
        let repeated = reader
            .inspect(
                request(None, Some(&id), None, None, &[]),
                &project,
                root.path(),
                &cancel,
            )
            .unwrap();
        assert_eq!(repeated["new_images"], 0);
        assert_eq!(repeated["visuals"], result["visuals"]);
        assert!(
            reader
                .inspect(
                    request(None, Some(&id), Some(0), Some(1), &[0]),
                    &project,
                    root.path(),
                    &cancel
                )
                .is_err()
        );
        assert!(
            reader
                .inspect(
                    request(None, Some(&id), None, None, &[]),
                    &project,
                    root.path(),
                    &AtomicBool::new(true)
                )
                .is_err()
        );
        let mut full = VisualReader::new(reader.scope.clone(), &vec![serde_json::json!({}); 8]);
        assert!(
            full.inspect(
                request(None, Some(&id), None, None, &[]),
                &project,
                root.path(),
                &cancel
            )
            .unwrap_err()
            .contains("Eight")
        );
        let mut bytes = VisualReader::new(reader.scope.clone(), &[]);
        bytes.bytes = MAX_VISUAL_BYTES;
        assert!(
            bytes
                .inspect(
                    request(None, Some(&id), None, None, &[]),
                    &project,
                    root.path(),
                    &cancel
                )
                .unwrap_err()
                .contains("byte budget")
        );
        assert_eq!(bytes.sent, 0);
        assert!(bytes.cache.is_empty());
    }
    #[test]
    fn images_on_different_tracks_are_available_without_selection_and_never_share_cache_keys() {
        let root = tempfile::tempdir().unwrap();
        let mut project = ProjectManifest::new("images", 5.0, 30);
        project.add_recording_track(TrackKind::Screen, "first.svg");
        project.add_recording_track(TrackKind::Camera, "second.svg");
        for (index, color) in ["red", "blue"].into_iter().enumerate() {
            project.assets[index].kind = AssetKind::Image;
            std::fs::write(root.path().join(&project.assets[index].relative_path),format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect width="100" height="100" fill="{color}"/></svg>"#)).unwrap();
        }
        let mut reader = VisualReader::default();
        let cancel = AtomicBool::new(false);
        let first = reader
            .inspect(
                request(Some("clip-screen"), None, None, None, &[]),
                &project,
                root.path(),
                &cancel,
            )
            .unwrap();
        let second = reader
            .inspect(
                request(Some("clip-camera"), None, None, None, &[]),
                &project,
                root.path(),
                &cancel,
            )
            .unwrap();
        assert_eq!(first["new_images"], 1);
        assert_eq!(second["new_images"], 1);
        assert_eq!(second["remaining_images"], 6);
        assert_ne!(
            first["_kelios_visual_images"][0]["data_url"],
            second["_kelios_visual_images"][0]["data_url"]
        );
        assert_eq!(
            reader
                .inspect(
                    request(Some("clip-screen"), None, None, None, &[]),
                    &project,
                    root.path(),
                    &cancel
                )
                .unwrap()["new_images"],
            0
        );
        assert!(
            reader
                .inspect(
                    request(None, Some("not-project-media"), None, None, &[]),
                    &project,
                    root.path(),
                    &cancel
                )
                .is_err()
        );
    }
    #[test]
    fn video_frames_respect_trim_speed_scope_and_exact_requested_times() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("source.mp4");
        let mut command = std::process::Command::new(
            std::env::var_os("KELIOS_FFMPEG").unwrap_or_else(|| "ffmpeg".into()),
        );
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let generated = command
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=160x90:r=30:d=4",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(
            generated.status.success(),
            "{}",
            String::from_utf8_lossy(&generated.stderr)
        );
        let mut project = ProjectManifest::new("video", 4.0, 30);
        project.add_recording_track(TrackKind::Screen, "source.mp4");
        let clip = &mut project.tracks[0].clips[0];
        clip.timeline_start_ticks = 1_000_000;
        clip.source_start_ticks = 1_000_000;
        clip.duration_ticks = 1_000_000;
        clip.source_duration_ticks = Some(2_000_000);
        clip.speed_milli = 2000;
        let mut reader = VisualReader::new(
            VisualScope::focused(&project, Some("clip-screen"), None, 0),
            &[],
        );
        let cancel = AtomicBool::new(false);
        let result = reader
            .inspect(
                request(
                    Some("clip-screen"),
                    None,
                    Some(1_000_000),
                    Some(2_000_000),
                    &[1_000_000, 1_500_000],
                ),
                &project,
                root.path(),
                &cancel,
            )
            .unwrap();
        assert_eq!(result["new_images"], 2);
        for (item, expected) in result["visuals"]
            .as_array()
            .unwrap()
            .iter()
            .zip([1_000_000u64, 2_000_000])
        {
            let source = item["source_ticks"]
                .as_str()
                .unwrap()
                .parse::<u64>()
                .unwrap();
            assert!(source.abs_diff(expected) < 40_000);
            let decoded = item["decoded_ticks"]
                .as_str()
                .unwrap()
                .parse::<u64>()
                .unwrap();
            assert!((1_000_000..2_000_000).contains(&decoded));
        }
        for args in [
            request(
                Some("clip-screen"),
                None,
                Some(0),
                Some(1_500_000),
                &[1_000_000],
            ),
            request(
                Some("clip-screen"),
                None,
                Some(1_000_000),
                Some(2_000_000),
                &[2_000_000],
            ),
            request(
                Some("clip-screen"),
                None,
                Some(1_000_000),
                Some(2_000_000),
                &[],
            ),
        ] {
            assert!(
                reader
                    .inspect(args, &project, root.path(), &cancel)
                    .is_err()
            );
        }
        assert_eq!(reader.sent, 2);
    }
}
