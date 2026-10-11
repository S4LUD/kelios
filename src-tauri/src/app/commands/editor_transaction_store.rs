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

fn editor_digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn editor_candidate_digest<'a>(
    project: &ProjectManifest,
    base: &str,
    generated: impl Iterator<Item = (&'a str, String)>,
) -> Result<String, String> {
    let files: BTreeMap<_, _> = generated.collect();
    Ok(editor_digest(
        &serde_json::to_vec(&(project, base, files)).map_err(|e| e.to_string())?,
    ))
}

fn editor_file_digest(file: &mut File, cancel: &AtomicBool) -> Result<String, String> {
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err("edit preparation canceled".into());
        }
        let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn editor_safe_relative(path: &str) -> Result<PathBuf, String> {
    let path = Path::new(path);
    if path.as_os_str().is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return Err("asset path must stay inside the authorized project".into());
    }
    Ok(path.to_owned())
}

fn editor_is_link(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

/// Reject traversal/reparse points; only create parents within the canonical root.
fn editor_scoped_path(
    root: &Path,
    relative: &str,
    create_parents: bool,
) -> Result<PathBuf, String> {
    let relative = editor_safe_relative(relative)?;
    let mut cursor = root.to_owned();
    let parts: Vec<_> = relative.components().collect();
    for (index, part) in parts.iter().enumerate() {
        cursor.push(part.as_os_str());
        match cursor.symlink_metadata() {
            Ok(metadata) if editor_is_link(&metadata) => {
                return Err("linked/reparse asset paths are not allowed".into())
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if create_parents && index + 1 < parts.len() {
                    std::fs::create_dir(&cursor).map_err(|e| e.to_string())?;
                }
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(cursor)
}

fn editor_read_bounded(path: &Path, maximum: u64) -> Result<Vec<u8>, String> {
    let metadata = path.symlink_metadata().map_err(|e| e.to_string())?;
    if editor_is_link(&metadata) || !metadata.is_file() || metadata.len() > maximum {
        return Err("transaction file is linked, invalid or too large".into());
    }
    let mut data = Vec::new();
    File::open(path)
        .map_err(|e| e.to_string())?
        .take(maximum + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > maximum {
        return Err("transaction file exceeded its size limit".into());
    }
    Ok(data)
}

/// File data is synced before a same-volume atomic replacement. Windows uses
/// write-through replacement; power-loss behavior still depends on the device.
fn editor_atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("missing transaction parent")?;
    if path
        .symlink_metadata()
        .is_ok_and(|m| editor_is_link(&m) || !m.is_file())
    {
        return Err("refusing to replace a linked or non-file destination".into());
    }
    let owner = editor_digest(
        path.file_name()
            .ok_or("missing target filename")?
            .to_string_lossy()
            .as_bytes(),
    );
    let temporary = parent.join(format!(
        ".kelios-write-{owner}-{}.tmp",
        uuid::Uuid::new_v4()
    ));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|e| e.to_string())?;
        file.write_all(bytes).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows::{
                core::PCWSTR,
                Win32::Storage::FileSystem::{
                    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
                },
            };
            let source: Vec<u16> = temporary.as_os_str().encode_wide().chain(Some(0)).collect();
            let target: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            unsafe {
                MoveFileExW(
                    PCWSTR(source.as_ptr()),
                    PCWSTR(target.as_ptr()),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            }
            .map_err(|e| e.to_string())?;
        }
        #[cfg(not(windows))]
        {
            std::fs::rename(&temporary, path).map_err(|e| e.to_string())?;
            File::open(parent)
                .and_then(|directory| directory.sync_all())
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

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

    fn validate_journal(&self, journal: &EditorTransactionJournal) -> Result<(), String> {
        if journal.version != 1
            || journal.manifest_bytes.len() as u64 > MAX_EDITOR_DOCUMENT_BYTES
            || journal.assets.len() > 100
            || editor_digest(&journal.manifest_bytes) != journal.manifest_hash
        {
            return Err("invalid or oversized transaction journal".into());
        }
        journal.project.validate().map_err(|e| e.to_string())?;
        let decoded: ProjectManifest = if self.combined {
            let payload: CombinedProjectCache =
                serde_json::from_slice(&journal.manifest_bytes).map_err(|e| e.to_string())?;
            let source = self
                .source
                .as_ref()
                .ok_or("combined transaction source unavailable")?;
            let (length, modified) = source_fingerprint(source)?;
            if payload.source_path != source.to_string_lossy()
                || payload.source_len != length
                || payload.source_modified_ms != modified
            {
                return Err("combined source identity changed; no cache was published".into());
            }
            payload.project
        } else {
            serde_json::from_slice(&journal.manifest_bytes).map_err(|e| e.to_string())?
        };
        if decoded != journal.project
            || editor_candidate_digest(
                &journal.project,
                &journal.base_fingerprint,
                journal
                    .assets
                    .iter()
                    .map(|a| (a.relative_path.as_str(), a.hash.clone())),
            )? != journal.candidate_hash
        {
            return Err("transaction candidate fingerprint mismatch".into());
        }
        let mut destinations = std::collections::HashSet::new();
        for (index, asset) in journal.assets.iter().enumerate() {
            let expected_prefix = format!("ai-{}-", journal.id);
            if !Path::new(&asset.relative_path)
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&expected_prefix))
                || !journal
                    .project
                    .assets
                    .iter()
                    .any(|a| a.generated && a.relative_path == asset.relative_path)
            {
                return Err("transaction asset is not an owned generated candidate asset".into());
            }
            if asset.stage_name != format!("stage-{}-{index}.bin", journal.id)
                || !destinations.insert(&asset.relative_path)
            {
                return Err("invalid or duplicate staged asset".into());
            }
            editor_scoped_path(&self.assets, &asset.relative_path, false)?;
        }
        Ok(())
    }

    fn finish_receipt(
        &self,
        journal: &EditorTransactionJournal,
        committed: bool,
    ) -> Result<EditorApplyReceipt, String> {
        let receipt = EditorApplyReceipt::new(
            journal.id.clone(),
            journal.candidate_hash.clone(),
            journal.approval_hash.clone(),
            committed,
        )?;
        editor_atomic_write(
            &self.id_path("receipt", &journal.id)?,
            &serde_json::to_vec(&receipt).map_err(|e| e.to_string())?,
        )?;
        // The durable receipt is published before pending state is removed.
        let _ = std::fs::remove_file(self.id_path("pending", &journal.id)?);
        for asset in &journal.assets {
            if let Ok(stage) = editor_scoped_path(&self.records, &asset.stage_name, false) {
                if stage.is_file() {
                    let _ = std::fs::remove_file(stage);
                }
            }
        }
        Ok(receipt)
    }

    fn recover(&self) -> Result<(), String> {
        let _lease = self.lock()?;
        self.recover_locked()
    }

    fn recover_locked(&self) -> Result<(), String> {
        let pending: Vec<_> = std::fs::read_dir(&self.records)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|e| e.file_name().to_string_lossy().starts_with("pending-"))
            .collect();
        if pending.len() > 100 {
            return Err("too many pending editor transactions".into());
        }
        for entry in pending {
            let journal: EditorTransactionJournal = serde_json::from_slice(&editor_read_bounded(
                &entry.path(),
                MAX_TRANSACTION_RECORD,
            )?)
            .map_err(|e| e.to_string())?;
            if entry.path() != self.id_path("pending", &journal.id)? {
                return Err("journal identity mismatch".into());
            }
            self.validate_journal(&journal)?;
            if let Some(receipt) = self.receipt(&journal.id)? {
                if receipt.candidate_hash != journal.candidate_hash
                    || receipt.approval_hash != journal.approval_hash
                {
                    return Err("receipt/journal conflict".into());
                }
                // A finalized receipt can survive alongside pending state after a crash.
                self.finish_receipt(&journal, receipt.committed)?;
                continue;
            }
            let current = self.manifest_hash()?;
            if current.as_deref() == Some(&journal.manifest_hash) {
                for asset in &journal.assets {
                    let path = editor_scoped_path(&self.assets, &asset.relative_path, false)?;
                    let mut file = File::open(path).map_err(|e| e.to_string())?;
                    if editor_file_digest(&mut file, &AtomicBool::new(false))? != asset.hash {
                        return Err("committed generated asset missing or modified".into());
                    }
                }
                self.finish_receipt(&journal, true)?;
            } else if current == journal.base_manifest_hash {
                // Manifest was never published. Keep the valid original and
                // retain immutable orphan assets rather than risk deleting history.
                self.finish_receipt(&journal, false)?;
            } else {
                return Err("external manifest change conflicts with pending recovery; no files were overwritten".into());
            }
        }
        // Only reserved, UUID-scoped staging files with no pending journal are
        // disposable. Published assets/history are never garbage-collected here.
        let mut receipts = Vec::new();
        for entry in std::fs::read_dir(&self.records).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(id) = name
                .strip_prefix("receipt-")
                .and_then(|s| s.strip_suffix(".json"))
            {
                if self.receipt(id)?.is_some() {
                    receipts.push((
                        entry
                            .metadata()
                            .and_then(|m| m.modified())
                            .map_err(|e| e.to_string())?,
                        entry.path(),
                    ));
                }
            } else if let Some(rest) = name
                .strip_prefix("stage-")
                .and_then(|s| s.strip_suffix(".bin"))
            {
                if let Some((id, index)) = rest.rsplit_once('-') {
                    if uuid::Uuid::parse_str(id).is_ok()
                        && index.parse::<usize>().is_ok_and(|i| i < 100)
                        && !self.id_path("pending", id)?.exists()
                    {
                        let stage = editor_scoped_path(&self.records, &name, false)?;
                        let _ = std::fs::remove_file(stage);
                    }
                }
            }
        }
        receipts.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, path) in receipts.into_iter().skip(100) {
            let _ = std::fs::remove_file(path);
        }
        let owner = editor_digest(
            self.manifest
                .file_name()
                .ok_or("missing manifest filename")?
                .to_string_lossy()
                .as_bytes(),
        );
        for parent in [
            &self.records,
            self.manifest.parent().ok_or("manifest parent missing")?,
        ] {
            for entry in std::fs::read_dir(parent).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.starts_with(".kelios-write-")
                    || (parent != &self.records
                        && !name.starts_with(&format!(".kelios-write-{owner}-")))
                {
                    continue;
                }
                let Some(stem) = name.strip_suffix(".tmp") else {
                    continue;
                };
                let Some(id) = stem.get(stem.len().saturating_sub(36)..) else {
                    continue;
                };
                if uuid::Uuid::parse_str(id).is_ok()
                    && entry.file_type().map_err(|e| e.to_string())?.is_file()
                    && !editor_is_link(&entry.metadata().map_err(|e| e.to_string())?)
                {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        Ok(())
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
            &kelios_project::serialize_bounded_json(&journal, MAX_TRANSACTION_RECORD as usize).map_err(|e| e.to_string())?,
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
