use super::*;

impl ProjectManifest {
    /// Called only by the exhaustive internal edit dispatcher.
    pub(super) fn apply_visual_edit(
        &mut self,
        operation: EditOperation,
    ) -> Result<(), ProjectEditError> {
        match operation {
            EditOperation::PatchCameraLayout {
                clip_id,
                mask,
                composition,
            } => {
                let (track, index) = self.clip_position(&clip_id)?;
                if self.tracks[track].kind != TrackKind::Camera
                    || (mask.is_none() && composition.is_none())
                {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let visual = &mut self.tracks[track].clips[index].visual;
                if let Some(mask) = mask {
                    visual.mask = mask;
                }
                if let Some(composition) = composition {
                    visual.composition = Some(composition);
                }
            }
            EditOperation::SetDrawingDocument { asset_id, document } => {
                if !self
                    .assets
                    .iter()
                    .any(|a| a.id == asset_id && a.kind == AssetKind::Annotations)
                {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                if let Some(existing) = self
                    .drawing_documents
                    .iter_mut()
                    .find(|v| v.asset_id == asset_id)
                {
                    existing.document = document;
                } else {
                    self.drawing_documents
                        .push(DrawingDocumentOverride { asset_id, document });
                }
            }
            EditOperation::ResetDrawingDocument { asset_id } => {
                let index = self
                    .drawing_documents
                    .iter()
                    .position(|v| v.asset_id == asset_id)
                    .ok_or(ProjectEditError::AdjustmentNotSupported)?;
                self.drawing_documents.remove(index);
            }
            EditOperation::SetCrop {
                clip_id,
                left,
                top,
                right,
                bottom,
            } => {
                if !matches!(
                    self.clip_asset_kind(&clip_id)?,
                    AssetKind::Video | AssetKind::Image
                ) {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let visual = &mut self.clip_mut(&clip_id)?.visual;
                visual.crop_left = left;
                visual.crop_top = top;
                visual.crop_right = right;
                visual.crop_bottom = bottom;
            }
            EditOperation::SetVisual {
                clip_id,
                position_x_milli,
                position_y_milli,
                scale_milli,
                opacity_milli,
            } => {
                if !matches!(
                    self.clip_asset_kind(&clip_id)?,
                    AssetKind::Video | AssetKind::Image
                ) {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let visual = &mut self.clip_mut(&clip_id)?.visual;
                visual.position_x_milli = position_x_milli;
                visual.position_y_milli = position_y_milli;
                visual.scale_milli = scale_milli;
                visual.opacity_milli = opacity_milli;
            }
            EditOperation::SetElementVisual {
                clip_id,
                position_x_milli,
                position_y_milli,
                scale_milli,
                opacity_milli,
                rotation_milli_degrees,
                entrance_animation,
                exit_animation,
                animation_duration_ticks,
            } => {
                let (track_index, clip_index) = self.clip_position(&clip_id)?;
                if self.tracks[track_index].kind != TrackKind::Stickers
                    || self.clip_asset_kind(&clip_id)? != AssetKind::Image
                {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let visual = &mut self.tracks[track_index].clips[clip_index].visual;
                visual.position_x_milli = position_x_milli;
                visual.position_y_milli = position_y_milli;
                visual.scale_milli = scale_milli;
                visual.opacity_milli = opacity_milli;
                visual.rotation_milli_degrees = rotation_milli_degrees;
                visual.entrance_animation = entrance_animation;
                visual.exit_animation = exit_animation;
                visual.animation_duration_ticks = animation_duration_ticks;
            }
            EditOperation::PatchElementVisual { clip_id, patch } => {
                let (track_index, clip_index) = self.clip_position(&clip_id)?;
                if self.tracks[track_index].kind != TrackKind::Stickers
                    || self.clip_asset_kind(&clip_id)? != AssetKind::Image
                {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let visual = &mut self.tracks[track_index].clips[clip_index].visual;
                if let Some(value) = patch.position_x_milli {
                    visual.position_x_milli = value;
                }
                if let Some(value) = patch.position_y_milli {
                    visual.position_y_milli = value;
                }
                if let Some(value) = patch.scale_milli {
                    visual.scale_milli = value;
                }
                if let Some(value) = patch.opacity_milli {
                    visual.opacity_milli = value;
                }
                if let Some(value) = patch.rotation_milli_degrees {
                    visual.rotation_milli_degrees = value;
                }
                if let Some(value) = patch.entrance_animation {
                    visual.entrance_animation = value;
                }
                if let Some(value) = patch.exit_animation {
                    visual.exit_animation = value;
                }
                if let Some(value) = patch.animation_duration_ticks {
                    visual.animation_duration_ticks = value;
                }
                if let Some(value) = patch.region_blur {
                    visual.region_blur = Some(value);
                }
            }

            _ => return Err(ProjectEditError::AdjustmentNotSupported),
        }
        Ok(())
    }
}
