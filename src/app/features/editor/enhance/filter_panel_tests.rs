use super::*;
use dioxus::dioxus_core::{AttributeValue,Mutation,VirtualDom};

#[test]
fn opening_the_gallery_only_creates_lightweight_descriptors_not_color_tables() {
    for preset in filter_presets() {
        let descriptor=filter_sample_descriptor(preset);
        assert!(descriptor.get("lut").is_none());
        assert_eq!(descriptor["preset_id"],preset.id);
        assert_eq!(descriptor["enabled"],!preset.settings.neutral());
        assert_eq!(descriptor["cache_key"],serde_json::to_value(preset.settings).unwrap());
        assert!(serde_json::to_vec(&descriptor).unwrap().len()<1024);
    }
}

fn paired_panels()->Element {
    let mut project=ProjectManifest::new("filters",4.0,30);
    project.add_recording_track(TrackKind::Screen,"screen.mp4");
    let session=use_signal(||Some(EditorSessionInfo {output_path:"project".into(),edit_revision:None,
        project,asset_paths:vec![],source_aspect_ratio:None,recovery_notice:None}));
    let busy=use_signal(||false);
    let error=use_signal(String::new);
    let can_undo=use_signal(||false);
    let can_redo=use_signal(||false);
    rsx! {
        FilterPanel {session,busy,error,can_undo,can_redo}
        FilterPanel {session,busy,error,can_undo,can_redo,clip_id:Some("clip-screen".into())}
    }
}

#[test]
fn both_panels_show_all_presets_once_in_named_groups_without_scope_or_category_selectors() {
    let mut dom=VirtualDom::new(paired_panels);
    let mutations=dom.rebuild_to_vec();
    let ids=mutations.edits.iter().filter_map(|edit|match edit {
        Mutation::SetAttribute {name:"id",value:AttributeValue::Text(id),..}
            if id.starts_with("editor-filter-sample-")=>Some(id.to_string()),_=>None,
    }).collect::<Vec<_>>();
    assert_eq!(ids.len(),140,"All 70 presets appear once per target");
    assert_eq!(ids.iter().collect::<std::collections::BTreeSet<_>>().len(),140,"Concurrent panels must not collide on canvas IDs");
    assert!(ids.iter().any(|id|id=="editor-filter-sample-track-original"));
    assert!(ids.iter().any(|id|id=="editor-filter-sample-clip-clip-screen-original"));
    for category in ["Essentials","Cinematic","Film & Analog","Portrait & Beauty","Nature & Landscape",
        "Urban & Night","Mood & Aesthetic","Social & Lifestyle","Black & White"] {
        assert_eq!(mutations.edits.iter().filter(|edit|matches!(edit,
            Mutation::SetAttribute {name:"aria-label",value:AttributeValue::Text(label),..} if *label==category)).count(),2);
    }
    assert!(!mutations.edits.iter().any(|edit|matches!(edit,
            Mutation::SetAttribute {name:"aria-label",value:AttributeValue::Text(label),..} if *label=="Filter scope" || *label=="Filter category" || *label=="Search filters")));
}
