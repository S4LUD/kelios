use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn overlay_camera(
    out: &mut [u8],
    source: (u32, u32),
    focus: kelios_focus::Vec2,
    cam: &SharedCamFeed,
    camera_enabled: &Arc<AtomicBool>,
    composite_camera: bool,
    prepared_cam: &mut Option<kelios_cam::CamFrame>,
    pip_current: &mut kelios_focus::PipCorner,
) {
    let (src_w, src_h) = (source.0 as f32, source.1 as f32);
    // Webcam PiP under the cursor overlay: latest frame only, placed
    // per the configured corner (`Auto` avoids the zoom focus).
    if composite_camera && camera_enabled.load(Ordering::Acquire) {
        let current_feed = cam
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(feed) = current_feed.as_ref() {
            let raw = feed.slot.lock().unwrap().clone();
            if let Some(raw) = raw {
                if let Some(requested_width) = feed.pip_width {
                    let (width, height) = crate::camera_composition::camera_dimensions(
                        requested_width,
                        feed.shape,
                        source,
                    );
                    let stale = prepared_cam.as_ref().is_none_or(|frame| {
                        frame.sequence != raw.sequence
                            || frame.width != width
                            || frame.height != height
                    });
                    if stale {
                        *prepared_cam = kelios_cam::resize_bgra_frame(&raw, width, height);
                    }
                } else {
                    *prepared_cam = Some(raw);
                }
            }
            if let Some(cf) = prepared_cam.as_ref() {
                let (px, py) = match feed.placement {
                    CameraPlacement::Corner(corner) => {
                        *pip_current =
                            kelios_focus::resolve_pip_corner(kelios_focus::PipResolveInput {
                                source_size: kelios_focus::Vec2::new(src_w, src_h),
                                focus,
                                pip_size: kelios_focus::Vec2::new(
                                    cf.width as f32,
                                    cf.height as f32,
                                ),
                                margin: 24.0,
                                requested: corner,
                                current: *pip_current,
                            });
                        kelios_focus::pip_position(
                            src_w,
                            src_h,
                            cf.width as f32,
                            cf.height as f32,
                            24.0,
                            *pip_current,
                        )
                    }
                    CameraPlacement::Absolute { x, y } => (
                        x.clamp(0, source.0.saturating_sub(cf.width) as i32) as f32,
                        y.clamp(0, source.1.saturating_sub(cf.height) as i32) as f32,
                    ),
                };
                transform::overlay_pip(
                    out,
                    source.0,
                    source.1,
                    &cf.data,
                    px as u32,
                    py as u32,
                    cf.width,
                    cf.height,
                    if feed.shape == CameraShape::Circle {
                        cf.width / 2
                    } else {
                        16
                    },
                    3,
                );
            }
        }
    }
}
