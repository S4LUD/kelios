use super::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::Component;

#[derive(Deserialize)]
struct BundleManifest {
    version: u32,
    engine: String,
    model: String,
    files: Vec<BundleFile>,
}
#[derive(Deserialize)]
struct BundleFile {
    path: String,
    sha256: String,
}
pub(super) fn verify_bundle_cancellable(
    root: &Path,
    model: &str,
    required: &[String],
    cancel: Option<&AtomicBool>,
) -> Result<(), String> {
    let check_cancel = || {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            Err("Caption generation canceled.".to_owned())
        } else {
            Ok(())
        }
    };
    check_cancel()?;
    if !cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        return Err("Local captions currently require Windows x64.".into());
    }
    let file = File::open(root.join("bundle.json")).map_err(|_| {
        "Caption creation is unavailable in this installation. Update or reinstall Kelios."
    })?;
    let mut bytes = Vec::new();
    file.take(64 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read the offline speech manifest.")?;
    if bytes.len() > 64 * 1024 {
        return Err("Invalid speech bundle manifest.".into());
    }
    let manifest: BundleManifest =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid speech bundle manifest.")?;
    if manifest.version != 1 || manifest.engine != "sherpa-onnx-1.13.8" || manifest.model != model {
        return Err("Unsupported speech pack. Reinstall the matching Kelios bundle.".into());
    }
    for path in required {
        if !manifest.files.iter().any(|f| &f.path == path) {
            return Err("The offline speech pack is incomplete.".into());
        }
    }
    // Corruption detection, not a signature. Pinned preparation inputs and
    // signed installers establish distribution provenance.
    for entry in manifest.files {
        let path = Path::new(&entry.path);
        if path
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err("Invalid speech bundle path.".into());
        }
        let mut file =
            File::open(root.join(path)).map_err(|_| "The offline speech pack is incomplete.")?;
        let mut hash = Sha256::new();
        let mut buffer = [0u8; 65536];
        loop {
            check_cancel()?;
            let count = file
                .read(&mut buffer)
                .map_err(|_| "Cannot read the speech pack.")?;
            if count == 0 {
                break;
            }
            hash.update(&buffer[..count]);
        }
        if format!("{:x}", hash.finalize()) != entry.sha256 {
            return Err(
                "The offline speech pack failed its integrity check. Reinstall Kelios.".into(),
            );
        }
    }
    Ok(())
}
