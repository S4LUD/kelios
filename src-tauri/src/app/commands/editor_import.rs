use editor_import_elements::create_editor_element_blocking;
use editor_import_media::import_editor_assets_blocking;
use editor_import_recording::stage_kelios_recording_import;

#[tauri::command]
async fn import_editor_assets(
    kind: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
) -> Result<OpResult<EditorEditResult>, String> {
    let expected = match kind.as_str() {
        "media" => "media",
        "video_track" => "media",
        "recording_track" => "recording",
        "audio" => "audio",
        "elements" => "elements",
        "canvas_pattern" => "canvas_pattern",
        _ => return Ok(OpResult::err("unsupported import type")),
    };
    let current = {
        let _mutation = state.20.lock().unwrap();
        match state.10.lock().unwrap().clone() {
            Some(session) => session,
            None => return Ok(OpResult::err("no editor project is open")),
        }
    };
    let recording_directory = default_out_dir(&app);
    let files = tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new().set_parent(&window);
        if expected == "recording" {
            return dialog
                .set_title("Import a Kelios recording folder")
                .set_directory(recording_directory)
                .pick_folder()
                .map(|folder| vec![folder]);
        }
        dialog = if expected == "media" {
            dialog.add_filter(
                "Video and images",
                &[
                    "mp4", "mkv", "mov", "webm", "avi", "png", "jpg", "jpeg", "webp", "bmp",
                ],
            )
        } else if expected == "audio" {
            dialog.add_filter(
                "Audio",
                &["wav", "mp3", "m4a", "aac", "flac", "ogg", "opus"],
            )
        } else {
            dialog.add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp"])
        };
        if expected == "canvas_pattern" { dialog.pick_file().map(|file|vec![file]) } else { dialog.pick_files() }
    })
    .await
    .map_err(|error| format!("could not open import dialog: {error}"))?;
    let Some(files) = files else {
        return Ok(OpResult::err("media import was canceled"));
    };
    if files.is_empty() || files.len() > 100 {
        return Ok(OpResult::err("select between 1 and 100 files"));
    }

    let import_kind = kind.clone();
    let import_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = import_app.state();
        let _mutation = state.20.lock().unwrap();
        let active = state
            .10
            .lock()
            .unwrap()
            .clone()
            .ok_or("no editor project is open")?;
        current
            .edit_revision
            .require_current(&active.edit_revision)?;
        let revision = active.edit_revision.next()?;
        let output_path = std::path::PathBuf::from(&active.output_path);
        let edited = import_editor_assets_blocking(
            &import_app,
            &output_path,
            &active.project,
            &import_kind,
            &files,
        )?;
        let mut history = state.12.lock().unwrap();
        history.ensure_project(&active.output_path);
        history.push_undo(EditorHistoryEntry {
            project: active.project,
            label: match import_kind.as_str() {
                "audio" => "Imported audio",
                "elements" => "Imported element",
                "canvas_pattern" => "Changed canvas image pattern",
                "recording_track" => "Imported Kelios recording",
                "video_track" => "Added media to video track",
                _ => "Imported media",
            }
            .into(),
        });
        history.redo.clear();
        *state.10.lock().unwrap() = Some(make_revised_editor_session(
            &import_app,
            output_path,
            edited.clone(),
            revision,
        ));
        Ok::<_, String>(EditorEditResult {
            project: edited,
            can_undo: true,
            can_redo: false,
        })
    })
    .await
    .map_err(|error| format!("media import task failed: {error}"))?;
    Ok(match result {
        Ok(value) => OpResult::ok(value),
        Err(error) => OpResult::err(error),
    })
}

fn editor_import_directory(output_path: &std::path::Path) -> std::path::PathBuf {
    if output_path.is_dir() {
        output_path.join("assets").join("imports")
    } else {
        let asset_root = output_path.parent().unwrap_or(output_path);
        let stem = output_path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("recording");
        asset_root
            .join(".kelios-imports")
            .join(safe_import_filename(stem))
    }
}

fn editor_asset_root(output_path: &std::path::Path) -> &std::path::Path {
    if output_path.is_dir() {
        output_path
    } else {
        output_path.parent().unwrap_or(output_path)
    }
}

fn editor_element_definition(kind: &str) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        "blur" => (
            "Blur region",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="360" viewBox="0 0 640 360"><rect width="640" height="360" fill="#76849e"/></svg>"##,
        ),
        "rectangle" => (
            "Rectangle",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="360" viewBox="0 0 640 360"><rect x="12" y="12" width="616" height="336" rx="36" fill="#8eabff"/></svg>"##,
        ),
        "circle" => (
            "Circle",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512"><circle cx="256" cy="256" r="238" fill="#8eabff"/></svg>"##,
        ),
        "arrow" => (
            "Arrow",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="320" viewBox="0 0 640 320"><path d="M24 112h376V36l216 124-216 124v-76H24z" fill="#8eabff"/></svg>"##,
        ),
        "star" => (
            "Star",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512"><path d="m256 22 67 151 165 17-123 111 35 163-144-83-144 83 35-163L24 190l165-17z" fill="#ffd972"/></svg>"##,
        ),
        "callout" => (
            "Callout",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="420" viewBox="0 0 640 420"><path d="M28 28h584v292H250l-122 78 34-78H28z" fill="#ffffff"/></svg>"##,
        ),
        _ => return None,
    })
}

fn text_element_svg(text: &str) -> Result<String, String> {
    text_element_svg_with_font(text, "Arial")
}

fn text_element_svg_with_font(text: &str, font_family: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 80 || text.chars().any(char::is_control) {
        return Err(String::from(
            "text must be between 1 and 80 printable characters",
        ));
    }
    let escaped = text
        .chars()
        .map(|character| match character {
            '&' => "&amp;".to_owned(),
            '<' => "&lt;".to_owned(),
            '>' => "&gt;".to_owned(),
            '"' => "&quot;".to_owned(),
            '\'' => "&apos;".to_owned(),
            _ => character.to_string(),
        })
        .collect::<String>();
    let font_family = element_font_attribute(font_family);
    let font_size = fitted_element_font_size(&escaped, &font_family, 1100.0, 76.0)?;
    Ok(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="320" viewBox="0 0 1280 320"><text x="640" y="160" dominant-baseline="middle" text-anchor="middle" font-family="{font_family}" font-size="{font_size:.1}" font-weight="700" fill="#ffffff" stroke="#000000" stroke-width="7" stroke-linejoin="round" paint-order="stroke">{escaped}</text></svg>"##
    ))
}

fn escape_element_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn styled_text_element_svg(
    text: &str,
    font: &str,
    style: &kelios_project::ElementTextStyle,
) -> Result<String, String> {
    let text = text.trim();
    if !style.is_valid()
        || text.is_empty()
        || text.chars().count() > 80
        || text.chars().any(|c| c.is_control() && c != '\n')
        || text.lines().count() > 4
    {
        return Err("Use 1–80 characters, up to four lines, and valid text settings.".into());
    }
    let font = element_font_attribute(font);
    let lines = text.lines().collect::<Vec<_>>();
    let mut size = f64::from(style.font_size);
    for line in &lines {
        let width = (1100.0
            - f64::from(style.letter_spacing.max(0))
                * line.chars().count().saturating_sub(1) as f64)
            .max(100.0);
        size = size.min(fitted_element_font_size(
            &escape_element_xml(line),
            &font,
            width,
            size,
        )?);
    }
    let spacing = f64::from(style.line_height_percent) / 100.0;
    size = size.min(260.0 / (1.0 + lines.len().saturating_sub(1) as f64 * spacing));
    let block = size * (1.0 + lines.len().saturating_sub(1) as f64 * spacing);
    let top = match style.vertical_alignment.as_str() {
        "top" => 30.0,
        "bottom" => 290.0 - block,
        _ => (320.0 - block) / 2.0,
    };
    let (x, anchor) = match style.alignment.as_str() {
        "left" => (90, "start"),
        "right" => (1190, "end"),
        _ => (640, "middle"),
    };
    let spans = lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            format!(
                r#"<tspan x="{x}" y="{:.1}">{}</tspan>"#,
                top + size / 2.0 + i as f64 * size * spacing,
                escape_element_xml(line)
            )
        })
        .collect::<String>();
    let italic = if style.italic { "italic" } else { "normal" };
    let stroke = if style.effect == "outline" {
        r##"stroke="#000000" stroke-width="7" stroke-linejoin="round" paint-order="stroke""##
    } else {
        ""
    };
    let shadow = if style.effect == "shadow" {
        format!(r##"<text transform="translate(4 5)" fill="#000000" opacity=".65">{spans}</text>"##)
    } else {
        String::new()
    };
    Ok(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="320" viewBox="0 0 1280 320"><g dominant-baseline="middle" text-anchor="{anchor}" font-family="{font}" font-size="{size:.1}" font-weight="{}" font-style="{italic}" letter-spacing="{}">{shadow}<text fill="#{:06x}" {stroke}>{spans}</text></g></svg>"##,
        style.weight, style.letter_spacing, style.color_rgb
    ))
}

#[cfg(test)]
mod styled_text_tests {
    use super::*;
    #[test]
    fn styled_text_escapes_and_outlines_multiline_portable_artwork() {
        let mut style=kelios_project::ElementTextStyle::default();
        style.font_size=24;style.weight=400;style.alignment="left".into();
        style.color_rgb=0x123456;style.effect="shadow".into();style.italic=true;
        let svg=styled_text_element_svg("Hello & <friends>\nSecond line","Arial",&style).unwrap();
        assert!(svg.contains("&amp; &lt;friends&gt;"));
        assert!(svg.contains("text-anchor=\"start\""));
        assert!(svg.contains("font-style=\"italic\""));
        assert!(svg.contains("#123456"));
        assert!(svg.contains("translate(4 5)"));
        let (outlined,bounds)=kelios_encode::outline_element_svg(svg.as_bytes()).unwrap();
        assert!(!outlined.contains("<text"));assert!(bounds[2]>0 && bounds[3]>0);
        for text in ["", "\u{0}", "one\ntwo\nthree\nfour\nfive"] {assert!(styled_text_element_svg(text,"Arial",&style).is_err());}
        style.font_size=0;assert!(styled_text_element_svg("Hello","Arial",&style).is_err());
    }
}

fn element_font_attribute(font: &str) -> String {
    escape_element_xml(&format!(
        "\"{}\", sans-serif",
        font.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

fn fitted_element_font_size(
    escaped_text: &str,
    escaped_font: &str,
    width: f64,
    maximum: f64,
) -> Result<f64, String> {
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="4096" height="512"><text x="0" y="200" font-family="{escaped_font}" font-size="{maximum}" font-weight="700">{escaped_text}</text></svg>"##
    );
    let measured =
        kelios_encode::svg_text_width(svg.as_bytes()).map_err(|error| error.to_string())?;
    if measured <= 0.0 {
        return Err("This text could not be rendered with the selected font.".into());
    }
    Ok(maximum * (width / measured).min(1.0))
}

#[cfg(test)]
fn shape_text_svg(kind: &str, text: &str, font: &str) -> Result<String, String> {
    shape_text_svg_sized(kind, text, font, 100)
}

fn shape_text_svg_sized(
    kind: &str,
    text: &str,
    font: &str,
    text_size_percent: u16,
) -> Result<String, String> {
    if text_size_percent == 0 {
        return Err("Text size must be greater than zero.".into());
    }
    let (_, base) = editor_element_definition(kind).ok_or("unsupported shape")?;
    if text.chars().count() > 80 || text.chars().any(char::is_control) {
        return Err("Use up to 80 printable characters.".into());
    }
    if text.trim().is_empty() {
        return Ok(base.to_owned());
    }
    let (x, y, width, columns, height) = match kind {
        "circle" => (256.0, 256.0, 310.0, 22, 280.0),
        "star" => (256.0, 266.0, 170.0, 16, 120.0),
        "arrow" => (240.0, 160.0, 350.0, 26, 72.0),
        "callout" => (320.0, 174.0, 500.0, 32, 230.0),
        _ => (320.0, 180.0, 520.0, 32, 260.0),
    };
    let chars = text.trim().chars().collect::<Vec<_>>();
    let lines = chars
        .chunks(columns)
        .map(|line| line.iter().collect::<String>().trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    let font = element_font_attribute(font);
    let mut size = 48.0f64;
    for line in &lines {
        size = size.min(fitted_element_font_size(
            &escape_element_xml(line),
            &font,
            width,
            48.0,
        )?);
    }
    size = size.min(height / (lines.len() as f64 * 1.15));
    size *= f64::from(text_size_percent) / 100.0;
    let mut markup = String::new();
    for (index, line) in lines.iter().enumerate() {
        let line_y = y + (index as f64 - (lines.len() - 1) as f64 / 2.0) * size * 1.15;
        markup.push_str(&format!(r##"<text x="{x}" y="{line_y:.2}" dominant-baseline="middle" text-anchor="middle" font-family="{font}" font-size="{size:.2}" font-weight="700" fill="#152435">{}</text>"##, escape_element_xml(line)));
    }
    let clip_x = x - width / 2.0;
    let clip_y = y - height / 2.0;
    Ok(base.replace("</svg>", &format!(r#"<defs><clipPath id="shape-label-area"><rect x="{clip_x}" y="{clip_y}" width="{width}" height="{height}"/></clipPath></defs><g clip-path="url(#shape-label-area)">{markup}</g></svg>"#)))
}

#[tauri::command]
async fn list_editor_fonts() -> OpResult<Vec<String>> {
    match tauri::async_runtime::spawn_blocking(kelios_encode::system_font_families).await {
        Ok(fonts) => OpResult::ok(fonts),
        Err(error) => OpResult::err(format!("Could not load system fonts: {error}")),
    }
}

#[cfg(test)]
mod text_element_tests {
    use super::text_element_svg;

    #[test]
    fn text_is_escaped_before_svg_rendering() {
        let svg = text_element_svg("A < B & C").unwrap();
        assert!(svg.contains("A &lt; B &amp; C"));
        assert!(!svg.contains("A < B"));
        assert!(text_element_svg("\n").is_err());
    }

    #[test]
    fn system_fonts_and_all_shape_labels_render_without_markup_injection() {
        let fonts = kelios_encode::system_font_families();
        let font = fonts.first().expect("Windows must expose installed fonts");
        let svg = super::text_element_svg_with_font("Hello world", font).unwrap();
        assert!(svg.contains(&super::escape_element_xml(font)));
        for kind in ["rectangle", "circle", "arrow", "star", "callout"] {
            let svg = super::shape_text_svg(kind, "A < B & C", font).unwrap();
            assert!(svg.contains("A &lt; B &amp; C"));
            assert!(svg.contains("<text "));
            assert!(kelios_encode::svg_text_width(svg.as_bytes()).unwrap() > 0.0);
            assert!(!super::shape_text_svg(kind, "", font).unwrap().contains("<text "));
        }
        assert!(super::shape_text_svg("rectangle", &"W".repeat(81), font).is_err());
        assert!(super::shape_text_svg("rectangle", "bad\ntext", font).is_err());
    }

    #[test]
    fn shape_label_size_changes_without_resizing_the_shape() {
        let font = kelios_encode::system_font_families().into_iter().next().unwrap();
        let normal = super::shape_text_svg_sized("rectangle", "Hi", &font, 100).unwrap();
        let bigger = super::shape_text_svg_sized("rectangle", "Hi", &font, 200).unwrap();
        assert!(normal.contains("font-size=\"48.00\""));
        assert!(bigger.contains("font-size=\"96.00\""));
        assert!(normal.contains("width=\"616\" height=\"336\""));
        assert!(bigger.contains("width=\"616\" height=\"336\""));
        assert!(bigger.contains("clip-path=\"url(#shape-label-area)\""));
        assert!(super::shape_text_svg_sized("rectangle", "Hi", &font, 0).is_err());
    }
}

#[tauri::command]
async fn create_editor_element(
    expected_revision: EditorRevision,
    kind: String,
    timeline_start_ticks: u64,
    text: Option<String>,
    clip_id: Option<String>,
    font_family: Option<String>,
    text_size_percent: Option<u16>,
    text_style: Option<kelios_project::ElementTextStyle>,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorEditResult> {
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor required.");}
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        create_editor_element_blocking(
            expected_revision,
            kind,
            timeline_start_ticks,
            text,
            clip_id,
            font_family,
            text_size_percent,
            text_style,
            app.clone(),
            state,
        )
    })
    .await
    {
        Ok(result) => result,
        Err(_) => OpResult::err("element creation failed"),
    }
}

fn safe_import_filename(value: &str) -> String {
    let cleaned = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    if cleaned.trim_matches(['.', '_']).is_empty() {
        String::from("media")
    } else {
        cleaned
    }
}

#[cfg(test)]
mod recording_import_tests {
    use super::*;
    fn ffmpeg(args:&[&str],output:&std::path::Path) {
        let executable=std::env::var_os("KELIOS_FFMPEG").unwrap_or_else(||"ffmpeg".into());
        let mut command=std::process::Command::new(executable);
        #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
        let result=command.args(["-v","error","-nostdin"]).args(args).arg(output).output().unwrap();
        assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    }
    fn recording(root:&std::path::Path)->ProjectManifest {
        ffmpeg(&["-f","lavfi","-i","color=c=blue:s=320x180:r=10:d=2","-c:v","libx264","-pix_fmt","yuv420p"],&root.join("screen.mp4"));
        ffmpeg(&["-f","lavfi","-i","color=c=red:s=80x80:r=10:d=2","-c:v","libx264","-pix_fmt","yuv420p"],&root.join("camera.mp4"));
        for (name,frequency) in [("microphone.wav","sine=frequency=440:duration=2"),("system.wav","sine=frequency=880:duration=2")] {
            ffmpeg(&["-f","lavfi","-i",frequency,"-c:a","pcm_s16le"],&root.join(name));
        }
        let mut project=ProjectManifest::new("recording-source",2.0,10);
        for (kind,path) in [(TrackKind::Screen,"screen.mp4"),(TrackKind::Microphone,"microphone.wav"),(TrackKind::SystemAudio,"system.wav"),(TrackKind::Camera,"camera.mp4")] {project.add_recording_track(kind,path);}
        project.set_camera_mask(kelios_project::VisualMask::Circle);
        std::fs::write(root.join("project.json"),kelios_project::encode_manifest(&project).unwrap()).unwrap();
        project
    }
    #[test]
    fn recording_import_copies_raw_tracks_independently_and_exports_them_without_changing_source() {
        let source=tempfile::tempdir().unwrap();
        let original=recording(source.path());
        let before=["screen.mp4","camera.mp4","microphone.wav","system.wav","project.json"].map(|name|std::fs::read(source.path().join(name)).unwrap());
        let destination=tempfile::tempdir().unwrap();
        std::fs::copy(source.path().join("screen.mp4"),destination.path().join("screen.mp4")).unwrap();
        let mut project=ProjectManifest::new("recording-target",1.0,30);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        let base=project.clone();
        let (mut edited,staged)=stage_kelios_recording_import(destination.path(),&project,source.path()).unwrap();
        assert_eq!(project,base);
        assert_eq!(edited.frame_rate,base.frame_rate);
        assert_eq!(edited.recording_source_asset_id,base.recording_source_asset_id);
        assert_eq!(edited.tracks[0].clips.len(),2);
        let audio=edited.tracks.iter().filter(|track|track.kind==TrackKind::Audio).collect::<Vec<_>>();
        assert_eq!(audio.len(),2);
        for track in &audio {assert_eq!(track.clips[0].timeline_start_ticks,1_000_000);assert_eq!(track.clips[0].source_start_ticks,0);assert_eq!(track.clips[0].duration_ticks,2_000_000);}
        let microphone=audio.iter().find(|track|track.name.ends_with("Microphone")).unwrap().clips[0].id.clone();
        let camera=edited.tracks.iter().find(|track|track.kind==TrackKind::Media).unwrap().clips[0].clone();
        assert!(camera.visual.composition.is_some());
        assert_eq!(camera.visual.mask,kelios_project::VisualMask::Circle);
        assert_eq!(edited.assets.len(),base.assets.len()+4);
        edited.apply_edit(EditOperation::TrimEnd {clip_id:microphone,delta_ticks:500_000}).unwrap();
        let output=destination.path().join("export.mp4");
        kelios_encode::export_editor_project(kelios_encode::EditorExportRequest {project:edited.clone(),assets:edited.assets.iter().map(|asset|(asset.id.clone(),destination.path().join(&asset.relative_path))).collect(),destination:output.clone(),quality:kelios_encode::EditorExportQuality::Original},
            kelios_encode::EditorExportControl {cancel:Arc::new(AtomicBool::new(false)),progress_milli:Arc::new(AtomicU64::new(0))}).unwrap();
        let probe=kelios_encode::probe_media(&output).unwrap();
        assert!(probe.has_audio);
        assert_eq!((probe.width,probe.height),(Some(320),Some(180)));
        assert_eq!(probe.fps,30);
        assert!((probe.duration_s-3.0).abs()<0.1);
        let rect=camera.visual.composition.unwrap();
        let mut command=std::process::Command::new(std::env::var_os("KELIOS_FFMPEG").unwrap_or_else(||"ffmpeg".into()));
        #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
        let frame=command.args(["-v","error","-ss","1.5","-i"]).arg(output).args(["-frames:v","1","-f","rawvideo","-pix_fmt","rgb24","pipe:1"]).output().unwrap();
        assert!(frame.status.success());assert_eq!(frame.stdout.len(),320*180*3);
        let x=(u32::from(rect.x_milli)*320/1000+u32::from(rect.width_milli)*320/2000) as usize;
        let y=(u32::from(rect.y_milli)*180/1000+u32::from(rect.height_milli)*180/2000) as usize;
        assert!(frame.stdout[(y*320+x)*3]>180,"Imported camera must be visible in export");
        assert_eq!(["screen.mp4","camera.mp4","microphone.wav","system.wav","project.json"].map(|name|std::fs::read(source.path().join(name)).unwrap()),before);
        assert_eq!(kelios_project::decode_manifest(&kelios_project::encode_manifest(&edited).unwrap(),"reopen").unwrap(),edited);
        assert_eq!(original.assets.len(),4);
        let copied=staged.directory.clone();drop(staged);
        assert!(!copied.exists(),"An uncommitted import must roll back its copied files");
        assert!(source.path().join("microphone.wav").is_file());
    }
    #[test]
    fn recording_import_rejects_self_and_missing_sources_before_publication() {
        let source=tempfile::tempdir().unwrap();
        let project=recording(source.path());
        assert!(stage_kelios_recording_import(source.path(),&project,source.path()).err().unwrap().contains("another recording"));
        let target=tempfile::tempdir().unwrap();
        std::fs::remove_file(source.path().join("microphone.wav")).unwrap();
        assert!(stage_kelios_recording_import(target.path(),&project,source.path()).is_err());
        assert!(!target.path().join("assets/imports").exists());
        assert!(source.path().join("project.json").is_file());
    }
}
