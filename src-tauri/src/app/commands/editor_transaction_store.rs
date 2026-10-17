use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

const MAX_TRANSACTION_PAYLOAD: usize = 16 * 1024 * 1024;
// Journal JSON includes the document's bytes as a numeric array (up to 4x),
// plus the project itself and bounded staging metadata. Keep writer and reader
// budgets aligned, while the generated-asset budget stays at 16 MiB.
const MAX_TRANSACTION_RECORD: u64 = MAX_EDITOR_DOCUMENT_BYTES * 5 + 2 * 1024 * 1024;

use editor_transaction_files::*;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct EditorApplyReceipt {
    id: String,
    candidate_hash: String,
    approval_hash: String,
    committed: bool,
    checksum: String,
}

impl EditorApplyReceipt {
    fn new(
        id: String,
        candidate_hash: String,
        approval_hash: String,
        committed: bool,
    ) -> Result<Self, String> {
        let checksum = editor_digest(
            &serde_json::to_vec(&(&id, &candidate_hash, &approval_hash, committed))
                .map_err(|e| e.to_string())?,
        );
        Ok(Self {
            id,
            candidate_hash,
            approval_hash,
            committed,
            checksum,
        })
    }
    fn verify(&self) -> Result<(), String> {
        if self.checksum
            != Self::new(
                self.id.clone(),
                self.candidate_hash.clone(),
                self.approval_hash.clone(),
                self.committed,
            )?
            .checksum
        {
            return Err("transaction receipt is corrupt; no replay was accepted".into());
        }
        Ok(())
    }
}

#[derive(Clone)]
struct EditorStagedAsset {
    relative_path: String,
    bytes: Vec<u8>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EditorPublishedAsset {
    relative_path: String,
    stage_name: String,
    hash: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EditorTransactionJournal {
    version: u32,
    id: String,
    candidate_hash: String,
    approval_hash: String,
    base_fingerprint: String,
    base_manifest_hash: Option<String>,
    manifest_hash: String,
    manifest_bytes: Vec<u8>,
    project: ProjectManifest,
    assets: Vec<EditorPublishedAsset>,
}

#[derive(Clone)]
struct EditorTransactionStore {
    manifest: PathBuf,
    assets: PathBuf,
    records: PathBuf,
    combined: bool,
    source: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditorCommitBoundary {
    Staged,
    Journaled,
    AssetPublished,
    BeforeManifest,
    ManifestPublished,
    ReceiptPublished,
}

impl EditorTransactionStore {
    fn lock(&self) -> Result<File, String> {
        let path = editor_scoped_path(&self.records, "coordinator.lock", false)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0);
        }
        options
            .open(path)
            .map_err(|_| "project transaction store is busy or unavailable".into())
    }
    fn new(
        manifest: PathBuf,
        assets: PathBuf,
        records: PathBuf,
        combined: bool,
    ) -> Result<Self, String> {
        let assets = assets.canonicalize().map_err(|e| e.to_string())?;
        let manifest_parent = manifest
            .parent()
            .ok_or("missing manifest directory")?
            .canonicalize()
            .map_err(|e| e.to_string())?;
        let manifest = manifest_parent.join(manifest.file_name().ok_or("missing manifest name")?);
        std::fs::create_dir_all(&records).map_err(|e| e.to_string())?;
        let records = records.canonicalize().map_err(|e| e.to_string())?;
        Ok(Self {
            manifest,
            assets,
            records,
            combined,
            source: None,
        })
    }

    fn manifest_hash(&self) -> Result<Option<String>, String> {
        match self.manifest.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
            Ok(_) => Ok(Some(editor_digest(&editor_read_bounded(
                &self.manifest,
                MAX_EDITOR_DOCUMENT_BYTES,
            )?))),
        }
    }

    fn id_path(&self, prefix: &str, id: &str) -> Result<PathBuf, String> {
        if uuid::Uuid::parse_str(id).is_err() || id.len() != 36 {
            return Err("invalid transaction identity".into());
        }
        editor_scoped_path(&self.records, &format!("{prefix}-{id}.json"), false)
    }

    fn receipt(&self, id: &str) -> Result<Option<EditorApplyReceipt>, String> {
        let path = self.id_path("receipt", id)?;
        if !path.exists() {
            return Ok(None);
        }
        let receipt: EditorApplyReceipt =
            serde_json::from_slice(&editor_read_bounded(&path, 4096)?)
                .map_err(|e| e.to_string())?;
        if receipt.id != id {
            return Err("receipt identity mismatch".into());
        }
        receipt.verify()?;
        Ok(Some(receipt))
    }

    fn fingerprint(
        &self,
        project: &ProjectManifest,
        cancel: &AtomicBool,
        seal: bool,
    ) -> Result<(String, Vec<File>), String> {
        let mut files = BTreeMap::new();
        let mut handles = Vec::new();
        for asset in &project.assets {
            if files.contains_key(&asset.relative_path) {
                continue;
            }
            let path = editor_scoped_path(&self.assets, &asset.relative_path, false)?;
            let mut options = OpenOptions::new();
            options.read(true);
            #[cfg(windows)]
            if seal {
                use std::os::windows::fs::OpenOptionsExt;
                options.share_mode(1); // FILE_SHARE_READ: no writers/deleters during commit.
            }
            #[cfg(not(windows))]
            let _ = seal;
            let mut file = options
                .open(&path)
                .map_err(|e| format!("asset unavailable: {e}"))?;
            if !file.metadata().map_err(|e| e.to_string())?.is_file() {
                return Err("asset is not a regular file".into());
            }
            let hash = editor_file_digest(&mut file, cancel)?;
            files.insert(asset.relative_path.clone(), hash);
            handles.push(file);
        }
        let bytes = serde_json::to_vec(&(project, self.manifest_hash()?, files))
            .map_err(|e| e.to_string())?;
        Ok((editor_digest(&bytes), handles))
    }

    fn commit(
        &self,
        id: &str,
        original: &ProjectManifest,
        candidate: &ProjectManifest,
        base_fingerprint: &str,
        approval_hash: &str,
        manifest_bytes: Vec<u8>,
        assets: &[EditorStagedAsset],
        cancel: &AtomicBool,
        mut boundary: impl FnMut(EditorCommitBoundary) -> Result<(), String>,
    ) -> Result<EditorApplyReceipt, String> {
        let _lease = self.lock()?;
        self.recover_locked()?;
        let candidate_hash = editor_candidate_digest(
            candidate,
            base_fingerprint,
            assets
                .iter()
                .map(|a| (a.relative_path.as_str(), editor_digest(&a.bytes))),
        )?;
        if let Some(receipt) = self.receipt(id)? {
            if receipt.candidate_hash != candidate_hash || receipt.approval_hash != approval_hash {
                return Err("transaction ID reused for different edits".into());
            }
            return Ok(receipt); // Never rewrite a later project on replay.
        }
        candidate.validate().map_err(|e| e.to_string())?;
        if assets.len() > 100
            || manifest_bytes.len() as u64 > MAX_EDITOR_DOCUMENT_BYTES
            || serde_json::to_vec(candidate)
                .map_err(|e| e.to_string())?
                .len()
                > MAX_EDITOR_MANIFEST_BYTES as usize
        {
            return Err("transaction exceeds project/resource limits".into());
        }
        if candidate == original {
            return Err("proposal contains no changes".into());
        }
        for asset in &candidate.assets {
            if let Some(previous) = original.assets.iter().find(|old| old.id == asset.id) {
                if previous != asset {
                    return Err("existing source asset metadata must remain immutable".into());
                }
            } else if !asset.generated
                || !assets
                    .iter()
                    .any(|staged| staged.relative_path == asset.relative_path)
            {
                return Err("new candidate assets must have validated staged content".into());
            }
        }
        let (current, _sealed_inputs) = self.fingerprint(original, cancel, true)?;
        if current != base_fingerprint {
            return Err("project or source files changed; regenerate the proposal".into());
        }
        if assets.iter().map(|a| a.bytes.len()).sum::<usize>() > MAX_TRANSACTION_PAYLOAD {
            return Err("generated assets exceed transaction limits".into());
        }
        let mut published = Vec::new();
        for (index, asset) in assets.iter().enumerate() {
            let destination = editor_scoped_path(&self.assets, &asset.relative_path, false)?;
            if destination.exists() {
                return Err("generated assets must use new immutable filenames".into());
            }
            let stage_name = format!("stage-{id}-{index}.bin");
            editor_atomic_write(
                &editor_scoped_path(&self.records, &stage_name, false)?,
                &asset.bytes,
            )?;
            published.push(EditorPublishedAsset {
                relative_path: asset.relative_path.clone(),
                stage_name,
                hash: editor_digest(&asset.bytes),
            });
        }
        boundary(EditorCommitBoundary::Staged)?;
        let journal = EditorTransactionJournal {
            version: 1,
            id: id.to_owned(),
            candidate_hash,
            approval_hash: approval_hash.to_owned(),
            base_fingerprint: base_fingerprint.to_owned(),
            base_manifest_hash: self.manifest_hash()?,
            manifest_hash: editor_digest(&manifest_bytes),
            manifest_bytes,
            project: candidate.clone(),
            assets: published,
        };
        self.validate_journal(&journal)?;
        if cancel.load(Ordering::Acquire) {
            return Err("edit canceled before commit".into());
        }
        editor_atomic_write(
            &self.id_path("pending", id)?,
            &kelios_project::serialize_bounded_json(&journal, MAX_TRANSACTION_RECORD as usize)
                .map_err(|e| e.to_string())?,
        )?;
        boundary(EditorCommitBoundary::Journaled)?;
        for asset in &journal.assets {
            let destination = editor_scoped_path(&self.assets, &asset.relative_path, true)?;
            let data = editor_read_bounded(
                &editor_scoped_path(&self.records, &asset.stage_name, false)?,
                MAX_TRANSACTION_PAYLOAD as u64,
            )?;
            if editor_digest(&data) != asset.hash || destination.exists() {
                return Err("staged asset changed or destination occupied".into());
            }
            // Native-generated UUID filename, never overwrite an existing asset.
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(destination)
                .map_err(|e| e.to_string())?;
            file.write_all(&data)
                .and_then(|_| file.sync_all())
                .map_err(|e| e.to_string())?;
            boundary(EditorCommitBoundary::AssetPublished)?;
        }
        boundary(EditorCommitBoundary::BeforeManifest)?;
        if cancel.load(Ordering::Acquire) {
            self.finish_receipt(&journal, false)?;
            return Err("edit canceled before manifest publication".into());
        }
        if self.manifest_hash()? != journal.base_manifest_hash {
            return Err(
                "manifest changed during publication; recovery retained the journal".into(),
            );
        }
        // Commit boundary: cancellation afterward cannot undo a committed edit.
        editor_atomic_write(&self.manifest, &journal.manifest_bytes)?;
        boundary(EditorCommitBoundary::ManifestPublished)?;
        let receipt = self.finish_receipt(&journal, true)?;
        boundary(EditorCommitBoundary::ReceiptPublished)?;
        Ok(receipt)
    }
}
