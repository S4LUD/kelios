use anyhow::{Context, Result};
use kelios_project::CursorAppearance;
use std::{collections::HashMap, path::PathBuf};

pub(super) fn prepare_cursor_assets(
    directory: &std::path::Path,
    appearances: impl Iterator<Item = CursorAppearance>,
) -> Result<HashMap<CursorAppearance, PathBuf>> {
    std::fs::create_dir_all(directory)?;
    let mut assets = HashMap::new();
    for appearance in appearances {
        if appearance == CursorAppearance::Hidden || assets.contains_key(&appearance) {
            continue;
        }
        let (name, svg) = cursor_svg(appearance);
        let destination = directory.join(format!("cursor-{name}.png"));
        render_svg(svg, &destination)?;
        assets.insert(appearance, destination);
    }
    Ok(assets)
}

fn cursor_svg(appearance: CursorAppearance) -> (&'static str, &'static [u8]) {
    match appearance {
        CursorAppearance::Arrow => (
            "arrow",
            include_bytes!("../../../assets/cursors/mouse-pointer-2.svg"),
        ),
        CursorAppearance::Hand => (
            "hand",
            include_bytes!("../../../assets/cursors/pointer.svg"),
        ),
        CursorAppearance::Grabbing => (
            "grabbing",
            include_bytes!("../../../assets/cursors/hand-grab.svg"),
        ),
        CursorAppearance::Pencil => (
            "pencil",
            include_bytes!("../../../assets/cursors/pencil.svg"),
        ),
        CursorAppearance::IBeam => (
            "ibeam",
            include_bytes!("../../../assets/cursors/text-cursor.svg"),
        ),
        CursorAppearance::Hidden => ("hidden", &[]),
    }
}

fn render_svg(svg: &[u8], destination: &std::path::Path) -> Result<()> {
    let tree = resvg::usvg::Tree::from_data(svg, &resvg::usvg::Options::default())
        .context("could not parse cursor SVG")?;
    // Render at the maximum supported Auto-Zoom cursor size. FFmpeg scales
    // this down per frame, keeping the post-zoom pointer sharp without ever
    // enlarging a low-resolution raster.
    let mut pixmap = resvg::tiny_skia::Pixmap::new(64, 64).context("invalid cursor canvas")?;
    let source = tree.size();
    let transform =
        resvg::tiny_skia::Transform::from_scale(64.0 / source.width(), 64.0 / source.height());
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    pixmap
        .save_png(destination)
        .with_context(|| format!("could not render {}", destination.display()))
}
