use super::*;

fn fixture() -> ProjectManifest {
    let mut p = ProjectManifest::new("caption-fit", 83.2, 30);
    p.add_recording_track(TrackKind::Screen, "image.png");
    p.assets[0].kind = AssetKind::Image;
    let base = p.tracks[0].clips[0].clone();
    let spans = [
        (0, 7_200_000),
        (7_200_000, 14_560_000),
        (14_560_000, 18_866_000),
        (18_866_000, 20_546_000),
        (20_546_000, 23_040_000),
        (24_610_000, 25_914_000),
        (28_419_999, 31_140_000),
        (31_140_000, 36_420_000),
        (36_420_000, 48_420_000),
        (48_420_000, 67_779_999),
    ];
    p.tracks[0].clips = spans
        .into_iter()
        .enumerate()
        .map(|(index, (start, end))| {
            let mut clip = base.clone();
            clip.id = format!("media-{}", index + 1);
            clip.timeline_start_ticks = start;
            clip.duration_ticks = end - start;
            clip
        })
        .collect();
    p.tracks[0].clips[5].source_duration_ticks = Some(4_639_999);
    p.add_recording_track(TrackKind::Microphone, "speech.wav");
    for (start, end) in [
        (0, 3_840_000),
        (3_840_000, 7_200_000),
        (7_200_000, 14_560_000),
        (14_560_000, 23_040_000),
        (23_040_000, 29_760_000),
    ] {
        p.apply_edit(EditOperation::AddCaption {
            start_ticks: start,
            end_ticks: end,
            text: "Caption".into(),
        })
        .unwrap();
    }
    p.validate().unwrap();
    p
}
fn operation(p: &ProjectManifest, adjust_neighbors: bool) -> EditOperation {
    EditOperation::FitMediaToCaptions {
        clip_id: "media-6".into(),
        transcript_id: p.transcripts[0].id.clone(),
        first_segment_id: p.transcripts[0].segments[4].id.clone(),
        last_segment_id: None,
        adjust_neighbors,
    }
}
#[test]
fn fit_caption_span_reproduces_sixth_image_fifth_caption_and_rolls_only_real_overlap() {
    let mut p = fixture();
    let before = p.clone();
    p.apply_edit(operation(&p, true)).unwrap();
    let clips = &p.tracks[0].clips;
    assert_eq!(
        (clips[5].timeline_start_ticks, clips[5].duration_ticks),
        (23_040_000, 6_720_000)
    );
    assert_eq!(
        (clips[6].timeline_start_ticks, clips[6].duration_ticks),
        (29_760_000, 1_380_000)
    );
    for index in [0, 1, 2, 3, 4, 7, 8, 9] {
        assert_eq!(clips[index], before.tracks[0].clips[index]);
    }
    assert_eq!(p.tracks[1], before.tracks[1]);
    assert_eq!(p.transcripts, before.transcripts);
    assert_eq!(p.caption_word_sync, before.caption_word_sync);
    assert_eq!(p.duration_ticks, before.duration_ticks);
    assert_eq!(p.assets, before.assets);
    assert_eq!(clips.len(), 10);
    let unchanged = p.clone();
    p.apply_edit(operation(&p, false)).unwrap();
    assert_eq!(
        p, unchanged,
        "Touching edges are valid and fitting is idempotent"
    );
}
#[test]
fn fit_caption_span_rejects_linked_fully_covered_or_disallowed_neighbor_changes_atomically() {
    let p = fixture();
    let mut candidate = p.clone();
    assert_eq!(
        candidate.apply_edit(operation(&p, false)),
        Err(ProjectEditError::CaptionFitOverlap)
    );
    assert_eq!(candidate, p);
    let mut linked = p.clone();
    linked.linked_clips = vec![vec!["media-7".into(), linked.tracks[1].clips[0].id.clone()]];
    let before = linked.clone();
    assert_eq!(
        linked.apply_edit(operation(&linked, true)),
        Err(ProjectEditError::CaptionFitLinked)
    );
    assert_eq!(linked, before);
    let op = EditOperation::FitMediaToCaptions {
        clip_id: "media-6".into(),
        transcript_id: p.transcripts[0].id.clone(),
        first_segment_id: p.transcripts[0].segments[2].id.clone(),
        last_segment_id: Some(p.transcripts[0].segments[4].id.clone()),
        adjust_neighbors: true,
    };
    assert_eq!(
        candidate.apply_edit(op),
        Err(ProjectEditError::CaptionFitWouldRemoveClip)
    );
    assert_eq!(candidate, p);
}
#[test]
fn fit_caption_span_trims_video_neighbor_source_without_shifting_its_end() {
    let mut p = fixture();
    let mut asset = p.assets[0].clone();
    asset.id = "neighbor-video".into();
    asset.kind = AssetKind::Video;
    asset.duration_ticks = 10_000_000;
    p.assets.push(asset);
    let neighbor = &mut p.tracks[0].clips[6];
    neighbor.asset_id = "neighbor-video".into();
    neighbor.source_start_ticks = 500_000;
    let end = neighbor.timeline_start_ticks + neighbor.duration_ticks;
    p.apply_edit(operation(&p, true)).unwrap();
    let neighbor = &p.tracks[0].clips[6];
    assert_eq!(neighbor.source_start_ticks, 1_840_001);
    assert_eq!(neighbor.timeline_start_ticks + neighbor.duration_ticks, end);
}
