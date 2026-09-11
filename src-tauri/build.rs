use std::{
    fs::File,
    io::{BufReader, Read},
    path::{Path, PathBuf},
};

fn main() {
    println!("cargo:rerun-if-env-changed=KELIOS_FFMPEG");
    package_ffmpeg();
    tauri_build::build()
}

/// Materializes Tauri's platform-suffixed sidecar at build time. Distribution
/// builds therefore package FFmpeg instead of depending on the end user's PATH.
fn package_ffmpeg() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let target = std::env::var("TARGET").expect("Cargo did not provide TARGET");
    let extension = if target.contains("windows") {
        ".exe"
    } else {
        ""
    };
    let destination = manifest
        .join("binaries")
        .join(format!("ffmpeg-{target}{extension}"));
    println!("cargo:rerun-if-changed={}", destination.display());

    let explicit_source = std::env::var_os("KELIOS_FFMPEG").map(PathBuf::from);
    if explicit_source.is_none() && destination.is_file() {
        // A preparation step may have placed a portable target-specific
        // sidecar already. Never replace it with an unrelated FFmpeg from
        // the build machine's PATH.
        return;
    }
    let source = explicit_source
        .or_else(find_ffmpeg_on_path)
        .filter(|path| path.is_file())
        .unwrap_or_else(|| {
            panic!("FFmpeg is required for a production build; set KELIOS_FFMPEG to its executable path")
        });
    copy_if_changed(&source, &destination);

    // Ship the upstream license next to app resources when the distribution
    // used on the build machine provides it.
    if let Some(root) = source.parent().and_then(Path::parent) {
        let license = root.join("LICENSE");
        if license.is_file() {
            copy_if_changed(
                &license,
                &manifest.join("resources/licenses/FFmpeg-LICENSE.txt"),
            );
        }
    }
}

fn find_ffmpeg_on_path() -> Option<PathBuf> {
    let output = std::process::Command::new(if cfg!(windows) { "where.exe" } else { "which" })
        .arg(if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        })
        .output()
        .ok()?;
    output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .next()
            .map(str::trim)
            .map(PathBuf::from)
    })?
}

fn copy_if_changed(source: &Path, destination: &Path) {
    if files_equal(source, destination) {
        return;
    }
    std::fs::create_dir_all(destination.parent().unwrap())
        .unwrap_or_else(|err| panic!("could not create sidecar directory: {err}"));
    std::fs::copy(source, destination).unwrap_or_else(|err| {
        panic!(
            "could not copy FFmpeg {} to {}: {err}",
            source.display(),
            destination.display()
        )
    });
}

fn files_equal(left: &Path, right: &Path) -> bool {
    let Ok(left_metadata) = std::fs::metadata(left) else {
        return false;
    };
    let Ok(right_metadata) = std::fs::metadata(right) else {
        return false;
    };
    if left_metadata.len() != right_metadata.len() {
        return false;
    }

    let Ok(left) = File::open(left) else {
        return false;
    };
    let Ok(right) = File::open(right) else {
        return false;
    };
    let mut left = BufReader::new(left);
    let mut right = BufReader::new(right);
    let mut left_buffer = [0_u8; 64 * 1024];
    let mut right_buffer = [0_u8; 64 * 1024];
    loop {
        let Ok(left_read) = left.read(&mut left_buffer) else {
            return false;
        };
        let Ok(right_read) = right.read(&mut right_buffer) else {
            return false;
        };
        if left_read != right_read || left_buffer[..left_read] != right_buffer[..right_read] {
            return false;
        }
        if left_read == 0 {
            return true;
        }
    }
}
