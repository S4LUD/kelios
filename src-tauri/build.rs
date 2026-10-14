use std::{
    fs::File,
    io::{BufReader, Read},
    path::{Path, PathBuf},
};

fn main() {
    println!("cargo:rerun-if-env-changed=KELIOS_FFMPEG");
    package_ffmpeg();
    // A production Windows installer must actually include the offline pack.
    // Ordinary development/CI builds may compile without downloading models.
    if std::env::var_os("CARGO_FEATURE_CUSTOM_PROTOCOL").is_some()
        && std::env::var("TARGET").unwrap_or_default() == "x86_64-pc-windows-msvc"
    {
        let pack = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
            .join("resources/speech/bundle.json");
        assert!(pack.is_file(), "Offline captions require the packaged English speech pack: run pwsh -File scripts/prepare-local-speech.ps1 before building the installer");
        verify_speech_bundle(&pack);
        let voice_pack = pack
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("voice/bundle.json");
        assert!(voice_pack.is_file(),"Prepare offline voice generation with scripts/prepare-local-voice.ps1 before building the installer");
        verify_speech_bundle(&voice_pack);
        println!("cargo:rerun-if-changed={}", pack.display());
    }
    tauri_build::build()
}

fn verify_speech_bundle(manifest_path: &Path) {
    use sha2::{Digest, Sha256};
    let manifest: serde_json::Value = serde_json::from_slice(
        &std::fs::read(manifest_path).expect("Cannot read offline speech manifest"),
    )
    .expect("Invalid offline speech manifest");
    let root = manifest_path.parent().unwrap();
    let files = manifest["files"]
        .as_array()
        .expect("Missing speech asset inventory");
    let mut required = if manifest["model"] == "kokoro-en-v0_19" {
        vec![
            "runtime/sherpa-onnx-offline-tts.exe",
            "runtime/onnxruntime.dll",
            "model/model.onnx",
            "model/voices.bin",
            "model/tokens.txt",
            "model/espeak-ng-data/phontab",
            "model/espeak-ng-data/phondata",
            "model/espeak-ng-data/phonindex",
            "model/espeak-ng-data/en_dict",
            "licenses/GPL-3.0.txt",
            "licenses/Voice-model-card.txt",
            "licenses/Kokoro-LICENSE.txt",
            "licenses/Distribution-and-build-information.md",
            "sources/asset-inventory.json",
        ]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>()
    } else {
        vec![
            "runtime/sherpa-onnx-offline.exe",
            "runtime/onnxruntime.dll",
            "runtime/sherpa-onnx-vad.exe",
            "model/encoder.int8.onnx",
            "model/decoder.int8.onnx",
            "model/joiner.int8.onnx",
            "model/silero_vad.onnx",
            "model/tokens.txt",
            "licenses/sherpa-onnx-LICENSE.txt",
            "licenses/ONNX-Runtime-ThirdPartyNotices.txt",
            "licenses/Eigen-COPYING-MPL2.txt",
            "licenses/Distribution-and-source-information.md",
            "licenses/CC-BY-4.0.txt",
            "licenses/Parakeet-model-card.txt",
            "licenses/Silero-VAD-LICENSE.txt",
        ]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>()
    };
    if manifest["model"] == "kokoro-en-v0_19" {
        let lock: serde_json::Value =
            serde_json::from_str(include_str!("../scripts/local-voice.lock.json")).unwrap();
        for source in lock["sources"].as_array().unwrap() {
            required.push(format!("sources/{}", source["name"].as_str().unwrap()));
        }
    }
    assert_eq!(manifest["version"], 1);
    assert_eq!(manifest["engine"], "sherpa-onnx-1.13.8");
    assert!(manifest["model"]=="parakeet-tdt-0.6b-v2-int8" || manifest["model"]=="kokoro-en-v0_19", "Outdated or unsupported offline speech model");
    for required in required {
        assert!(
            files.iter().any(|entry| entry["path"] == required),
            "Required speech asset/notice missing: {required}"
        );
    }
    for entry in files {
        let relative = Path::new(entry["path"].as_str().expect("Invalid speech asset path"));
        assert!(
            relative
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_))),
            "Unsafe speech asset path"
        );
        let path = root.join(relative);
        let mut file = File::open(&path).expect("Missing offline speech asset");
        let mut hash = Sha256::new();
        let mut buffer = [0u8; 65536];
        loop {
            let count = file
                .read(&mut buffer)
                .expect("Cannot read offline speech asset");
            if count == 0 {
                break;
            }
            hash.update(&buffer[..count]);
        }
        assert_eq!(
            format!("{:x}", hash.finalize()),
            entry["sha256"].as_str().unwrap(),
            "Speech asset failed integrity check: {}",
            path.display()
        );
        println!("cargo:rerun-if-changed={}", path.display());
    }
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
