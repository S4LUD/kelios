use super::*;

impl EditorTransactionStore {
    pub(super) fn validate_journal(
        &self,
        journal: &EditorTransactionJournal,
    ) -> Result<(), String> {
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

    pub(super) fn finish_receipt(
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

    pub(super) fn recover(&self) -> Result<(), String> {
        let _lease = self.lock()?;
        self.recover_locked()
    }

    pub(super) fn recover_locked(&self) -> Result<(), String> {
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
}
