use std::{env, fs, path::PathBuf};

fn main() {
    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let cursor_dir = manifest_dir.join("../../assets/cursors");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());

    for (source, output) in [
        ("mouse-pointer-2.svg", "cursor_arrow.rgba"),
        ("pointer.svg", "cursor_hand.rgba"),
        ("text-cursor.svg", "cursor_ibeam.rgba"),
        ("hand-grab.svg", "cursor_grabbing.rgba"),
        ("pencil.svg", "cursor_pencil.rgba"),
    ] {
        let source = cursor_dir.join(source);
        println!("cargo:rerun-if-changed={}", source.display());
        render_svg(&source, &out_dir.join(output));
    }
}

fn render_svg(source: &std::path::Path, output: &std::path::Path) {
    let data = fs::read(source)
        .unwrap_or_else(|error| panic!("failed to read cursor SVG {}: {error}", source.display()));
    let tree = resvg::usvg::Tree::from_data(&data, &resvg::usvg::Options::default())
        .unwrap_or_else(|error| panic!("failed to parse cursor SVG {}: {error}", source.display()));
    let size = tree.size().to_int_size();
    assert_eq!((size.width(), size.height()), (32, 32));
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size.width(), size.height())
        .expect("cursor pixmap dimensions must be valid");
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    fs::write(output, pixmap.data())
        .unwrap_or_else(|error| panic!("failed to write {}: {error}", output.display()));
}
