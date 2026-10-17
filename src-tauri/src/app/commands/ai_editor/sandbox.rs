use super::*;

pub(super) struct AiPlanEngine {
    pub(super) base: ProjectManifest,
    pub(super) candidate: ProjectManifest,
    pub(super) permission: kelios_ai_contract::ReadPermission,
    pub(super) approved_words: std::collections::HashSet<String>,
    pub(super) calls: Vec<EditorAiToolCall>,
    pub(super) store: EditorTransactionStore,
    pub(super) folder: String,
    pub(super) id: String,
    pub(super) fingerprint: String,
    pub(super) _source_leases: Vec<std::fs::File>,
    pub(super) render_cache: std::cell::RefCell<BTreeMap<String, Vec<u8>>>,
}
impl AiPlanEngine {
    pub(super) fn dispatch(
        &mut self,
        call: ai_connection::planner::ToolCall,
        cancel: &AtomicBool,
    ) -> Result<serde_json::Value, String> {
        let validated = kelios_ai_contract::validate_call(&call.name, call.arguments.clone())?;
        let read = kelios_ai_contract::capabilities()
            .iter()
            .find(|c| c.name == call.name)
            .is_some_and(|c| c.access == kelios_ai_contract::Access::Read);
        if read {
            let mut project = self.candidate.clone();
            let mut permission = kelios_ai_contract::ReadPermission::default();
            if let Some((id, _, _)) = &self.permission.transcript {
                for t in &mut project.transcripts {
                    t.segments
                        .iter_mut()
                        .for_each(|s| s.words.retain(|w| self.approved_words.contains(&w.id)));
                    t.segments.retain(|s| !s.words.is_empty());
                }
                if let Some(t) = project.transcripts.iter().find(|t| &t.id == id) {
                    let start = t
                        .segments
                        .iter()
                        .flat_map(|s| &s.words)
                        .map(|w| w.start_ticks)
                        .min();
                    let end = t
                        .segments
                        .iter()
                        .flat_map(|s| &s.words)
                        .map(|w| w.end_ticks)
                        .max();
                    if let (Some(start), Some(end)) = (start, end) {
                        permission.transcript = Some((id.clone(), start, end));
                    }
                }
            }
            if let kelios_ai_contract::ValidatedCall::Drawings(args) = &validated {
                if project.drawing_document(&args.asset.0).is_none() {
                    let asset = project
                        .assets
                        .iter()
                        .find(|a| a.id == args.asset.0 && a.kind == AssetKind::Annotations)
                        .ok_or("annotation asset unavailable")?;
                    let bytes = editor_read_bounded(
                        &editor_scoped_path(&self.store.assets, &asset.relative_path, false)?,
                        4 * 1024 * 1024,
                    )?;
                    let document =
                        serde_json::from_slice(&bytes).map_err(|_| "invalid drawing sidecar")?;
                    project
                        .apply_edit(EditOperation::SetDrawingDocument {
                            asset_id: args.asset.0.clone(),
                            document,
                        })
                        .map_err(|_| "unsupported drawing document")?;
                }
            }
            return kelios_ai_contract::read(&project, validated, &permission);
        }
        let mut calls = self.calls.clone();
        calls.push(EditorAiToolCall {
            name: call.name,
            arguments: call.arguments,
        });
        let steps = editor_ai_steps(calls.clone(), &self.base, &self.permission)?;
        let (candidate, _) = compile_editor_steps(
            &self.base,
            &steps,
            &self.id,
            &self.folder,
            |svg| {
                let hash = editor_digest(svg.as_bytes());
                if let Some(bytes) = self.render_cache.borrow().get(&hash) {
                    return Ok(bytes.clone());
                }
                let path = self
                    .store
                    .records
                    .join(format!("render-{}.png", uuid::Uuid::new_v4()));
                let result = kelios_encode::render_svg_asset(svg.as_bytes(), &path)
                    .map_err(|_| "Could not render proposed element".to_owned())
                    .and_then(|_| editor_read_bounded(&path, MAX_TRANSACTION_PAYLOAD as u64));
                let _ = std::fs::remove_file(path);
                let bytes = result?;
                if self
                    .render_cache
                    .borrow()
                    .values()
                    .map(Vec::len)
                    .sum::<usize>()
                    + bytes.len()
                    > MAX_TRANSACTION_PAYLOAD
                {
                    return Err("generated preview exceeds limits".into());
                }
                self.render_cache.borrow_mut().insert(hash, bytes.clone());
                Ok(bytes)
            },
            cancel,
        )?;
        self.calls = calls;
        self.candidate = candidate;
        Ok(
            serde_json::json!({"validated_in_sandbox":true,"saved_project_changed":false,"pending_operations":self.calls.len(),"candidate_duration_ticks":self.candidate.duration_ticks.to_string()}),
        )
    }
}
