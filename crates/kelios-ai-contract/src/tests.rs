use super::*;

#[test]
fn published_registry_matches_executable_allowlist() {
    let published = include_str!("../../../docs/AI_TOOL_CAPABILITIES.md").replace("\r\n", "\n");
    assert_eq!(published, markdown_inventory(), "Update the generated inventory when changing the registry");
    let mut names = std::collections::HashSet::new();
    for capability in capabilities() {
        assert!(names.insert(capability.name), "Duplicate tool name");
        assert!(!BLOCKED.iter().any(|(name, _)| *name == capability.name));
    }
    for forbidden in ["apply_editor_proposal", "export", "delete_file", "set_api_key"] {
        assert!(validate_call(forbidden, json!({})).is_err());
    }
}

#[test]
fn bundled_editing_skills_are_discoverable_read_only_and_closed_to_arbitrary_files() {
    let project = ProjectManifest::new("skills", 5.0, 30);
    let catalog = editing_skill_catalog();
    assert_eq!(catalog.as_array().unwrap().len(), 6);
    for skill in catalog.as_array().unwrap() {
        let call = validate_call("get_editing_skill", json!({"skill":skill["id"]})).unwrap();
        assert!(instruction(call.clone()).is_err());
        let result = read(&project, call, &Default::default()).unwrap();
        assert_eq!(result["version"],2);
        assert_eq!(result["saved_project_changed"],false);
        assert!(result["instructions"].as_str().unwrap().len()>500);
    }
    for args in [json!({"skill":"../../private"}),json!({"skill":"caption_alignment","path":"secret.md"}),json!({"skill":"shell"})] {
        assert!(validate_call("get_editing_skill", args).is_err());
    }
}

fn samples() -> Vec<(&'static str, Value)> {
    vec![
        ("fit_media_to_captions",json!({"clip":"clip-screen","transcript":"t","first":"s","adjust_neighbors":true})),
        ("align_media_to_caption",json!({"track":"track-screen","transcript":"captions","segment":"sentence","items":[{"clip":"image-3","phrase":"Nico was a kind boy"}]})),
        ("get_project", json!({})),
        ("get_editing_skill", json!({"skill":"caption_alignment"})),
        ("select_tools",json!({"names":["set_canvas"]})),
        ("get_zooms", json!({"offset":0,"limit":50})),
        (
            "get_drawings",
            json!({"asset":"asset-annotations","offset":0,"limit":50}),
        ),
        (
            "set_zoom",
            json!({"id":"z","start":"0","end":"2000000","enter":"100000","exit":"100000","scale_milli":2000,"focus_x":5000,"focus_y":5000}),
        ),
        ("remove_zoom_override", json!({"id":"z"})),
        (
            "patch_camera",
            json!({"clip":"clip-camera","mask":"circle","composition":{"x_milli":700,"y_milli":700,"width_milli":200,"height_milli":200}}),
        ),
        (
            "set_drawing_document",
            json!({"asset":"asset-annotations","snapshots":[{"at":"0","view_box":{"x":0,"y":0,"width":10000,"height":10000},"strokes":[{"id":"1","tool":"pen","color":[255,0,0,255],"width_milli":10,"points":[{"x":1000,"y":1000}]}]}]}),
        ),
        (
            "reset_drawing_document",
            json!({"asset":"asset-annotations"}),
        ),
        ("get_tracks", json!({"offset":0,"limit":50})),
        ("get_clips", json!({"offset":0,"limit":50})),
        ("get_assets", json!({"offset":0,"limit":50})),
        (
            "get_transcript",
            json!({"transcript":"t","start":"0","end":"1000000","offset":0,"limit":10}),
        ),
        (
            "set_video_adjustment",
            json!({"property":"brightness","value":10}),
        ),
        ("reset_video_adjustments", json!({})),
        (
            "trim_start",
            json!({"clip":"clip-screen","removed":"1000000"}),
        ),
        (
            "trim_end",
            json!({"clip":"clip-screen","removed":"1000000"}),
        ),
        (
            "split_clip",
            json!({"clip":"clip-screen","at":"2000000","right_alias":"right"}),
        ),
        (
            "move_clip",
            json!({"clip":"clip-screen","delta_ticks":1000000}),
        ),
        ("remove_clip", json!({"clip":"clip-screen"})),
        (
            "remove_ranges",
            json!({"ranges":[{"start":"0","end":"1000000"}]}),
        ),
        (
            "set_track_speed",
            json!({"track":"track-screen","speed_milli":2000}),
        ),
        (
            "set_canvas",
            json!({"aspect":"portrait","background_rgb":0,"padding_percent":5}),
        ),
        (
            "set_audio",
            json!({"clip":"clip-microphone","gain_milli":1500,"muted":false}),
        ),
        (
            "set_audio_fades",
            json!({"clip":"clip-microphone","fade_in":"100000","fade_out":null}),
        ),
        (
            "set_track_muted",
            json!({"track":"track-microphone","muted":true}),
        ),
        (
            "place_asset",
            json!({"asset":"asset-screen","at":"0","as_element":false}),
        ),
        ("append_asset", json!({"asset":"asset-screen"})),
        (
            "set_text",
            json!({"text":"Hello","at":"0","alias":"title","replace_clip":null}),
        ),
        (
            "add_shape",
            json!({"kind":"arrow","at":"0","alias":"arrow"}),
        ),
        (
            "patch_element",
            json!({"clip":"element","opacity_milli":800}),
        ),
        (
            "add_caption",
            json!({"start":"0","end":"1000000","text":"Hello"}),
        ),
        ("remove_caption", json!({"segment":"s"})),
        (
            "correct_caption",
            json!({"transcript":"t","segment":"s","text":"Hello"}),
        ),
        (
            "correct_word",
            json!({"transcript":"t","word":"w","text":"Hello"}),
        ),
        (
            "remove_transcript_words",
            json!({"transcript":"t","words":["w"]}),
        ),
        ("set_captions_enabled", json!({"enabled":true})),
        ("set_caption_style", json!({"style":"outline"})),
    ]
}

#[test]
fn every_registered_tool_has_valid_and_unknown_field_cases() {
    let cases = samples().into_iter().chain(crate::editing_tests::samples()).collect::<Vec<_>>();
    assert_eq!(cases.len(), capabilities().len());
    let mut names = std::collections::HashSet::new();
    for (name, mut arguments) in cases {
        assert!(names.insert(name));
        assert!(validate_call(name, arguments.clone()).is_ok(), "{name}");
        if capabilities()
            .iter()
            .find(|c| c.name == name)
            .unwrap()
            .access
            == Access::Propose
        {
            assert!(
                instruction(validate_call(name, arguments.clone()).unwrap()).is_ok(),
                "adapter missing: {name}"
            );
        }
        arguments
            .as_object_mut()
            .unwrap()
            .insert("shell_command".into(), json!("forbidden"));
        assert!(validate_call(name, arguments).is_err(), "{name}");
    }
}

#[test]
fn schemas_and_semantics_reject_bounds_and_forbidden_tools() {
    for (name, args) in [
        ("get_clips", json!({"offset":0,"limit":51})),
        (
            "set_audio",
            json!({"clip":"c","gain_milli":2001,"muted":false}),
        ),
        ("set_track_speed", json!({"track":"t","speed_milli":1750})),
        (
            "set_video_adjustment",
            json!({"property":"grain","value":-1}),
        ),
        ("set_canvas", json!({"padding_percent":21})),
        ("patch_element", json!({"clip":"c","opacity_milli":1001})),
        (
            "set_text",
            json!({"text":"x".repeat(81),"at":"0","alias":"t","replace_clip":null}),
        ),
    ] {
        assert!(validate_call(name, args).is_err(), "{name}");
    }
    for tool in [
        "apply_editor_proposal",
        "export",
        "delete_file",
        "set_api_key",
        "set_recording_microphone_enabled",
        "single_clip_speed",
        "manual_zoom",
    ] {
        assert!(validate_call(tool, json!({})).is_err());
    }
    for value in ["01", "-1", "1.5", "18446744073709551616"] {
        assert!(Ticks(value.into()).value().is_err());
    }
    assert_eq!(Ticks(u64::MAX.to_string()).value().unwrap(), u64::MAX);
}

#[test]
fn all_enhancements_come_from_the_project_enum_without_duplicates() {
    for (property, _) in VideoAdjustmentProperty::ALL {
        let args = json!({"property":property,"value":10});
        assert!(instruction(validate_call("set_video_adjustment", args).unwrap()).is_ok());
    }
    assert_eq!(VideoAdjustmentProperty::ALL.len(), 13);
}

#[test]
fn reads_do_not_leak_file_names_paths_or_transcript_without_permission() {
    let mut project = ProjectManifest::new("private-name", 5.0, 30);
    project.add_recording_track(TrackKind::Screen, "private-file.mp4");
    for name in ["get_project", "get_tracks", "get_clips", "get_assets"] {
        let args = if name == "get_project" {
            json!({})
        } else {
            json!({"offset":0,"limit":10})
        };
        let bytes = read(
            &project,
            validate_call(name, args).unwrap(),
            &ReadPermission::default(),
        )
        .unwrap()
        .to_string();
        assert!(!bytes.contains("private-name") && !bytes.contains("private-file"));
    }
    let args = json!({"transcript":"t","start":"0","end":"1000000","offset":0,"limit":10});
    assert!(
        read(
            &project,
            validate_call("get_transcript", args).unwrap(),
            &ReadPermission::default()
        )
        .is_err()
    );
}

#[test]
fn timeline_reads_exclude_unused_assets_and_number_clips_by_time() {
    let mut project=ProjectManifest::new("timeline-order",10.0,30);
    project.add_recording_track(TrackKind::Screen,"private.mp4");
    let mut unused=project.assets[0].clone();
    unused.id="unused-import".into();
    project.assets.insert(0,unused);
    let track=&mut project.tracks[0];
    let mut early=track.clips[0].clone();
    early.id="z-early".into();
    early.duration_ticks=1_000_000;
    track.clips[0].id="a-later".into();
    track.clips[0].timeline_start_ticks=4_000_000;
    track.clips.push(early);
    let read_tool=|name,args|read(&project,validate_call(name,args).unwrap(),&ReadPermission::default()).unwrap();
    let timeline=read_tool("get_assets",json!({"offset":0,"limit":10}));
    assert_eq!(timeline["scope"],"timeline");
    assert_eq!(timeline["total"],1);
    assert!(!timeline.to_string().contains("unused-import"));
    let library=read_tool("get_assets",json!({"offset":0,"limit":10,"scope":"library"}));
    assert_eq!(library["total"],2);
    assert_eq!(library["items"][0]["id"],"unused-import");
    let page=read_tool("get_assets",json!({"offset":1,"limit":1}));
    assert_eq!(page["items"].as_array().unwrap().len(),0);
    let clips=read_tool("get_clips",json!({"offset":0,"limit":10}));
    assert_eq!(clips["items"][0]["id"],"z-early");
    assert_eq!(clips["items"][0]["timeline_ordinal"],1);
    assert_eq!(clips["items"][0]["track_kind"],"screen");
    assert_eq!(clips["items"][1]["timeline_ordinal"],2);
    let page=read_tool("get_clips",json!({"offset":1,"limit":1}));
    assert_eq!(page["items"][0]["timeline_ordinal"],2);
    assert!(validate_call("get_assets",json!({"offset":0,"limit":1,"scope":"filesystem"})).is_err());
}

#[test]
fn caption_reads_return_measured_phrase_times_or_a_sync_requirement() {
    let mut project=ProjectManifest::new("phrase-boundaries",8.0,30);
    project.add_recording_track(TrackKind::Microphone,"private.wav");
    project.apply_edit(EditOperation::AddCaption{start_ticks:0,end_ticks:4_000_000,text:"Hello, world!".into()}).unwrap();
    let args=json!({"offset":0,"limit":5});
    let read_segments=|p:&ProjectManifest,allowed|read(p,validate_call("get_caption_segments",args.clone()).unwrap(),&ReadPermission{project_transcripts:allowed,..Default::default()}).unwrap();
    let before=read_segments(&project,true);
    assert_eq!(before["items"][0]["phrase_timing"]["status"],"word_sync_required");
    assert_eq!(before["items"][0]["phrase_timing"]["exact"],false);
    assert_eq!(before["items"][0]["phrase_timing"]["action"],"sync_caption_words");
    assert!(before["items"][0]["phrase_timing"]["words"].is_null());
    let track=project.tracks[0].id.clone();
    project.sync_caption_words(&track,&[
        TranscriptWord{id:"measured-1".into(),text:"hello".into(),start_ticks:500_000,end_ticks:1_000_000},
        TranscriptWord{id:"measured-2".into(),text:"world".into(),start_ticks:2_000_000,end_ticks:2_500_000}
    ]).unwrap();
    let after=read_segments(&project,true);
    let timing=&after["items"][0]["phrase_timing"];
    assert_eq!(timing["status"],"aligned");
    assert_eq!(timing["words"][0]["text"],"Hello,");
    assert_eq!(timing["words"][0]["start_ticks"],"500000");
    assert_eq!(timing["words"][1]["end_ticks"],"2500000");
    let redacted=read_segments(&project,false);
    assert!(redacted["items"][0]["phrase_timing"]["words"].is_null());
    assert!(!redacted.to_string().contains("Hello"));
    project.caption_word_sync.values_mut().next().unwrap().outdated=true;
    assert_eq!(read_segments(&project,true)["items"][0]["phrase_timing"]["status"],"word_sync_required");
}

#[test]
fn deterministic_fake_provider_only_proposes_and_matches_manual_operations() {
    let script = vec![
        (
            "set_video_adjustment".into(),
            json!({"property":"brightness","value":10}),
        ),
        ("set_canvas".into(), json!({"padding_percent":5})),
    ];
    let mut project = ProjectManifest::new("offline", 5.0, 30);
    for instruction in fake_provider::plan(&script).unwrap() {
        if let Instruction::Edit(operation) = instruction {
            project.apply_edit(operation).unwrap();
        } else {
            panic!("expected edit")
        }
    }
    assert_eq!(project.video_adjustments.brightness, 10);
    assert_eq!(project.output_canvas.padding_percent, 5);
    assert!(fake_provider::plan(&[("apply_editor_proposal".into(), json!({}))]).is_err());
}

#[test]
fn transcript_consent_is_range_bounded_and_pagination_is_explicit() {
    let mut project = ProjectManifest::new("transcript", 5.0, 30);
    project
        .apply_edit(EditOperation::AddCaption {
            start_ticks: 0,
            end_ticks: 1_000_000,
            text: "Private words".into(),
        })
        .unwrap();
    let id = project.transcripts[0].id.clone();
    let permission = ReadPermission { project_transcripts:false,
        transcript: Some((id.clone(), 0, 1_000_000)),
    };
    let args = json!({"transcript":id,"start":"0","end":"1000000","offset":0,"limit":1});
    let result = read(
        &project,
        validate_call("get_transcript", args).unwrap(),
        &permission,
    )
    .unwrap();
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
    let args = json!({"transcript":id,"start":"0","end":"2000000","offset":0,"limit":1});
    assert!(
        read(
            &project,
            validate_call("get_transcript", args).unwrap(),
            &permission
        )
        .is_err()
    );
}

#[test]
fn every_tool_rejects_wrong_argument_types_and_missing_required_fields() {
    for (name, args) in samples().into_iter().chain(crate::editing_tests::samples()) {
        let capability = capabilities().iter().find(|c| c.name == name).unwrap();
        for field in capability.parameters["required"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let mut missing = args.clone();
            missing
                .as_object_mut()
                .unwrap()
                .remove(field.as_str().unwrap());
            assert!(
                validate_call(name, missing).is_err(),
                "{name}: missing {field}"
            );
        }
        for field in args.as_object().unwrap().keys() {
            let mut invalid = args.clone();
            // None of these argument fields permits an object, including optional/null fields.
            invalid[field] = json!({"injected":"not a typed value"});
            assert!(
                validate_call(name, invalid).is_err(),
                "{name}: wrong type {field}"
            );
        }
        assert!(
            validate_call(name, json!([])).is_err(),
            "{name}: array payload"
        );
    }
}

#[test]
fn payload_entity_range_and_enum_limits_are_enforced_before_compilation() {
    for (name, args) in [
        ("get_tracks", json!({"offset":100001,"limit":1})),
        ("get_assets", json!({"offset":0,"limit":0})),
        ("remove_clip", json!({"clip":""})),
        ("remove_clip", json!({"clip":"x".repeat(129)})),
        ("remove_clip", json!({"clip":"x".repeat(MAX_CALL_BYTES)})),
        ("trim_start", json!({"clip":"c","removed":"01"})),
        ("trim_end", json!({"clip":"c","removed":1000})),
        (
            "move_clip",
            json!({"clip":"c","delta_ticks":9007199254740992i64}),
        ),
        ("remove_ranges", json!({"ranges":[]})),
        (
            "remove_ranges",
            json!({"ranges":vec![json!({"start":"0","end":"1"});101]}),
        ),
        (
            "remove_ranges",
            json!({"ranges":[{"start":"0","end":"1","file":"no"}]}),
        ),
        ("set_canvas", json!({"aspect":"cinema"})),
        ("set_canvas", json!({"background_rgb":16777216})),
        (
            "set_video_adjustment",
            json!({"property":"exposure","value":101}),
        ),
        (
            "set_video_adjustment",
            json!({"property":"unknown","value":1}),
        ),
        ("patch_element", json!({"clip":"c","scale_milli":99})),
        (
            "patch_element",
            json!({"clip":"c","rotation_milli_degrees":360001}),
        ),
        ("patch_element", json!({"clip":"c","entrance":"bounce"})),
        ("add_shape", json!({"kind":"<svg/>","at":"0","alias":"a"})),
        (
            "add_caption",
            json!({"start":"0","end":"1","text":"x".repeat(513)}),
        ),
        (
            "correct_caption",
            json!({"transcript":"t","segment":"s","text":"x".repeat(4097)}),
        ),
        (
            "correct_word",
            json!({"transcript":"t","word":"w","text":""}),
        ),
        (
            "remove_transcript_words",
            json!({"transcript":"t","words":[]}),
        ),
        ("set_caption_style", json!({"style":"rainbow"})),
        ("get_zooms", json!({"offset":0,"limit":51})),
        ("get_drawings", json!({"asset":"a","offset":0,"limit":51})),
        (
            "set_zoom",
            json!({"id":"z","start":"0","end":"10","enter":"0","exit":"0","scale_milli":4001,"focus_x":5000,"focus_y":5000}),
        ),
        ("patch_camera", json!({"clip":"c","mask":"diamond"})),
        (
            "patch_camera",
            json!({"clip":"c","composition":{"x_milli":0,"y_milli":0,"width_milli":0,"height_milli":200}}),
        ),
        (
            "set_drawing_document",
            json!({"asset":"a","snapshots":vec![json!({"at":"0","view_box":{"x":0,"y":0,"width":10000,"height":10000},"strokes":[]});1025]}),
        ),
    ] {
        assert!(validate_call(name, args).is_err(), "{name}");
    }
    for (name, args) in [
        ("set_canvas", json!({})),
        ("set_audio_fades", json!({"clip":"c"})),
        ("patch_element", json!({"clip":"c"})),
        ("patch_camera", json!({"clip":"c"})),
        (
            "trim_start",
            json!({"clip":"c","removed":"18446744073709551616"}),
        ),
    ] {
        assert!(
            instruction(validate_call(name, args).unwrap()).is_err(),
            "{name}"
        );
    }
}

#[test]
fn bounded_reads_preserve_exact_ticks_without_allocating_the_entire_clip_list() {
    let mut project = ProjectManifest::new("bounded", 5.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    let clip = &mut project.tracks[0].clips[0];
    clip.visual.animation_duration_ticks = u64::MAX;
    clip.audio.fade_in_ticks = u64::MAX;
    clip.audio.fade_out_ticks = u64::MAX;
    let template = clip.clone();
    project.tracks[0].clips = (0..1000)
        .map(|i| {
            let mut clip = template.clone();
            clip.id = format!("clip-{i}");
            clip
        })
        .collect();
    let result = read(
        &project,
        validate_call("get_clips", json!({"offset":999,"limit":50})).unwrap(),
        &ReadPermission::default(),
    )
    .unwrap();
    assert_eq!(result["total"], 1000);
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
    let clip = &result["items"][0];
    assert_eq!(clip["id"], "clip-999");
    assert_eq!(clip["source_duration_ticks"], "5000000");
    assert_eq!(
        clip["visual"]["animation_duration_ticks"],
        u64::MAX.to_string()
    );
    assert_eq!(clip["audio"]["fade_in_ticks"], u64::MAX.to_string());
    assert_eq!(clip["audio"]["fade_out_ticks"], u64::MAX.to_string());
    let result = read(
        &project,
        validate_call("get_project", json!({})).unwrap(),
        &ReadPermission::default(),
    )
    .unwrap();
    assert!(result.get("tracks").is_none());
    assert_eq!(result["track_count"], 1);
}

#[test]
fn oversized_read_and_fake_provider_budgets_fail_closed() {
    let mut project = ProjectManifest::new("bounded", 5.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    // Legacy manifest IDs may be larger than the current tool's Entity bound.
    project.tracks[0].id = "x".repeat(MAX_RESPONSE_BYTES);
    assert!(
        read(
            &project,
            validate_call("get_tracks", json!({"offset":0,"limit":1})).unwrap(),
            &ReadPermission::default()
        )
        .is_err()
    );
    assert!(fake_provider::plan(&vec![("reset_video_adjustments".into(), json!({})); 33]).is_err());
}

#[test]
fn all_direct_edit_fixtures_succeed_on_the_shared_manual_project_path() {
    let mut base = ProjectManifest::new("manual-equivalence", 8.0, 30);
    for (kind, path) in [
        (TrackKind::Screen, "screen.mp4"),
        (TrackKind::Microphone, "mic.wav"),
        (TrackKind::Camera, "camera.mp4"),
        (TrackKind::Annotations, "annotations.json"),
    ] {
        base.add_recording_track(kind, path);
    }
    base.assets.push(ProjectAsset {
        id: "shape".into(),
        kind: AssetKind::Image,
        relative_path: "shape.png".into(),
        display_name: None,
        is_element: true,
        generated: false,
        duration_ticks: 5_000_000,
        waveform: None,
    });
    base.apply_edit(EditOperation::AddAssetToTimeline {
        asset_id: "shape".into(),
        timeline_start_ticks: 0,
        as_element: true,
    })
    .unwrap();
    base.tracks
        .iter_mut()
        .find(|t| t.kind == TrackKind::Stickers)
        .unwrap()
        .clips[0]
        .id = "element".into();
    base.transcripts.push(TranscriptTrack {
        id: "t".into(),
        language: "en".into(),
        source_track_id: Some("track-screen".into()),
        segments: vec![TranscriptSegment {
            id: "s".into(),
            start_ticks: 0,
            end_ticks: 1_000_000,
            linked_media: true,
            words: vec![TranscriptWord {
                id: "w".into(),
                text: "Original".into(),
                start_ticks: 0,
                end_ticks: 1_000_000,
            }],
        }],
    });
    base.apply_edit(EditOperation::SetZoomOverride {
        zoom: ZoomOverride {
            id: "z".into(),
            start_ticks: 0,
            end_ticks: 2_000_000,
            enter_ticks: 100_000,
            exit_ticks: 100_000,
            scale_milli: 2000,
            focus_x: 5000,
            focus_y: 5000,
        },
    })
    .unwrap();
    base.apply_edit(EditOperation::SetDrawingDocument {
        asset_id: "asset-annotations".into(),
        document: AnnotationDocument {
            version: 1,
            snapshots: vec![],
        },
    })
    .unwrap();
    base.validate().unwrap();
    let mut direct = 0;
    for (name, args) in samples() {
        let call = validate_call(name, args).unwrap();
        let is_read = capabilities()
            .iter()
            .find(|c| c.name == name)
            .unwrap()
            .access
            == Access::Read;
        if is_read {
            continue;
        }
        if let Instruction::Edit(operation) = instruction(call).unwrap() {
            direct += 1;
            let mut manual = base.clone();
            if name == "add_caption" {
                manual.transcripts.clear();
            }
            if name == "fit_media_to_captions" {manual.assets[0].kind=AssetKind::Image;}
            let mut grouped = manual.clone();
            manual
                .apply_edit(operation.clone())
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            grouped.apply_edits(&[operation]).unwrap();
            assert_eq!(manual, grouped, "{name}");
            manual.validate().unwrap();
        }
    }
    assert_eq!(direct, 27);
}
