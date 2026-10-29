use super::*;

pub(super) fn create_editor_element_blocking(
    expected_revision: EditorRevision,
    kind: String,
    timeline_start_ticks: u64,
    text: Option<String>,
    clip_id: Option<String>,
    font_family: Option<String>,
    text_size_percent: Option<u16>,
    text_style: Option<kelios_project::ElementTextStyle>,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<EditorEditResult> {
    let _mutation = state.20.lock().unwrap();
    let current = match state.10.lock().unwrap().clone() {
        Some(session) => session,
        None => return OpResult::err("no editor project is open"),
    };
    if let Err(error)=expected_revision.require_current(&current.edit_revision){return OpResult::err(error);}
    if kind=="blur" && (clip_id.is_some() || text.as_ref().is_some_and(|value|!value.trim().is_empty())) {
        return OpResult::err("Change blur regions using their region controls, not text settings.");
    }
    let text_style = text_style.unwrap_or_default();
    if !text_style.is_valid() {
        return OpResult::err("Choose valid text appearance settings.");
    }
    let text_size_percent = if kind == "text" {
        100
    } else {
        text_size_percent.unwrap_or(100)
    };
    if text_size_percent == 0 {
        return OpResult::err("Text size must be greater than zero.");
    }
    let fonts = kelios_encode::system_font_families();
    let font_family = match font_family {
        Some(font) => match fonts
            .iter()
            .find(|family| family.eq_ignore_ascii_case(&font))
        {
            Some(family) => family.clone(),
            None => {
                return OpResult::err(
                    "That font is not installed. Choose an available system font.",
                )
            }
        },
        None => fonts
            .iter()
            .find(|family| family.as_str() == "Arial")
            .or_else(|| fonts.first())
            .cloned()
            .unwrap_or_default(),
    };
    if font_family.is_empty() {
        return OpResult::err("No system fonts are available.");
    }
    let element_text = text
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned);
    let (name, svg) = if kind == "text" {
        let value = text.unwrap_or_default();
        let svg = match styled_text_element_svg(&value, &font_family, &text_style) {
            Ok(svg) => svg,
            Err(error) => return OpResult::err(error),
        };
        (format!("Text: {}", value.trim()), svg)
    } else {
        let Some((name, _)) = editor_element_definition(&kind) else {
            return OpResult::err("unsupported element type");
        };
        let svg = match shape_text_svg_sized(
            &kind,
            element_text.as_deref().unwrap_or(""),
            &font_family,
            text_size_percent,
        ) {
            Ok(svg) => svg,
            Err(error) => return OpResult::err(error),
        };
        (name.to_owned(), svg)
    };
    let revision = match current.edit_revision.next() {
        Ok(revision) => revision,
        Err(error) => return OpResult::err(error),
    };
    let output_path = std::path::PathBuf::from(&current.output_path);
    let import_dir = editor_import_directory(&output_path);
    if let Err(error) = std::fs::create_dir_all(&import_dir) {
        return OpResult::err(format!("could not create the element folder: {error}"));
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let destination = import_dir.join(format!("element-{kind}-{nonce}.svg"));
    let (outlined, bounds) = match kelios_encode::outline_element_svg(svg.as_bytes()) {
        Ok(result) => result,
        Err(error) => return OpResult::err(format!("could not outline the element: {error:#}")),
    };
    if let Err(error) = std::fs::write(&destination, outlined.as_bytes()) {
        return OpResult::err(format!("could not save the vector element: {error}"));
    }
    let asset_root = editor_asset_root(&output_path);
    let canonical_root = match asset_root.canonicalize() {
        Ok(path) => path,
        Err(error) => {
            return OpResult::err(format!("could not resolve the project folder: {error}"));
        }
    };
    let relative_path = match destination.canonicalize().ok().and_then(|path| {
        path.strip_prefix(&canonical_root)
            .ok()
            .map(std::path::Path::to_path_buf)
    }) {
        Some(path) => path.to_string_lossy().replace('\\', "/"),
        None => return OpResult::err("could not create a portable element path"),
    };
    let mut edited = current.project.clone();
    let asset_id = format!("asset-element-{nonce}");
    let element_duration = clip_id
        .as_ref()
        .and_then(|id| {
            current
                .project
                .tracks
                .iter()
                .flat_map(|track| &track.clips)
                .find(|clip| &clip.id == id)
        })
        .and_then(|clip| {
            current
                .project
                .assets
                .iter()
                .find(|asset| asset.id == clip.asset_id)
        })
        .map(|asset| asset.duration_ticks)
        .unwrap_or_else(|| if edited.duration_ticks == 0 {
            3 * u64::from(edited.timebase.ticks_per_second)
        } else { edited.duration_ticks });
    edited.assets.push(ProjectAsset {
        id: asset_id.clone(),
        kind: AssetKind::Image,
        display_name: Some(name.clone()),
        is_element: true,
        generated: true,
        relative_path,
        duration_ticks: element_duration,
        waveform: None,
    });
    edited.element_designs.insert(
        asset_id.clone(),
        kelios_project::ElementDesign {
            kind: kind.clone(),
            text: element_text,
            font_family,
            text_size_percent,
            text_style,
            bounds: Some(bounds),
        },
    );
    let change = if let Some(clip_id) = clip_id {
        let Some(clip) = edited
            .tracks
            .iter_mut()
            .filter(|track| track.kind == TrackKind::Stickers)
            .flat_map(|track| track.clips.iter_mut())
            .find(|clip| clip.id == clip_id)
        else {
            let _ = std::fs::remove_file(&destination);
            return OpResult::err("selected text element is unavailable");
        };
        let previous_is_text = current
            .project
            .assets
            .iter()
            .find(|asset| asset.id == clip.asset_id && asset.generated)
            .and_then(|asset| asset.display_name.as_deref())
            .is_some_and(|name| name.starts_with("Text: "));
        let previous_kind = current
            .project
            .element_designs
            .get(&clip.asset_id)
            .map(|design| design.kind.as_str());
        if previous_kind != Some(kind.as_str()) && !(kind == "text" && previous_is_text) {
            let _ = std::fs::remove_file(&destination);
            return OpResult::err("selected element does not match this editable shape or text");
        }
        clip.asset_id = asset_id.clone();
        edited.validate().map_err(|error| error.to_string())
    } else {
        edited
            .apply_edit(EditOperation::AddAssetToTimeline {
                asset_id:asset_id.clone(),
                timeline_start_ticks,
                as_element: true,
            })
            .map_err(|error| error.to_string())
    };
    if kind=="blur" && change.is_ok() {
        for clip in edited.tracks.iter_mut().flat_map(|track| &mut track.clips).filter(|clip|clip.asset_id==asset_id) {
            clip.visual=kelios_project::VisualAdjustment {scale_milli:300,region_blur:Some(kelios_project::RegionBlur{height_milli:200,strength_percent:60}),..Default::default()};
        }
    }
    let change=change.and_then(|()|edited.validate().map_err(|error|error.to_string()));
    if let Err(error) = change {
        let _ = std::fs::remove_file(destination);
        return OpResult::err(error);
    }
    if let Err(error) = persist_editor_project(&app, &output_path, &edited) {
        let _ = std::fs::remove_file(destination);
        return OpResult::err(error);
    }
    let mut history = state.12.lock().unwrap();
    history.ensure_project(&current.output_path);
    history.push_undo(EditorHistoryEntry {
        project: current.project,
        label: if kind == "text" {
            String::from("Changed text overlay")
        } else {
            format!("Added {name}")
        },
    });
    history.redo.clear();
    *state.10.lock().unwrap() = Some(make_revised_editor_session(
        &app,
        output_path,
        edited.clone(),
        revision,
    ));
    OpResult::ok(EditorEditResult {
        project: edited,
        can_undo: true,
        can_redo: false,
    })
}
