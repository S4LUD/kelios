use super::*;

#[derive(Serialize)]
pub(super) struct CapturePreviewArgs {
    pub(super) id: String,
    pub(super) after: Option<u64>,
}

/// Paints a binary native source preview onto one picker card.
pub(super) fn blit_capture_preview(canvas_id: &str, raw: &JsValue) -> Option<u64> {
    let sequence = blit_rgba_frame(raw, canvas_id)?;
    if let Some(canvas) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(canvas_id))
    {
        canvas.set_class_name("loaded");
    }
    Some(sequence)
}

pub(super) fn capture_preview_canvas_id(id: &str) -> String {
    let safe = id
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect::<String>();
    format!("capture-preview-{safe}")
}

#[derive(Serialize)]
pub(super) struct CameraFrameArgs {
    pub(super) after: Option<u64>,
}

/// Blits a binary RGBA IPC response directly onto a canvas. Returns the frame
/// sequence, or `None` for an empty/malformed response.
pub(super) fn blit_rgba_frame(raw: &JsValue, canvas_id: &str) -> Option<u64> {
    const HEADER: u32 = 16;
    let bytes = js_sys::Uint8Array::new(raw);
    if bytes.length() < HEADER {
        return None;
    }
    let read_u32 = |offset: u32| {
        u32::from_le_bytes([
            bytes.get_index(offset),
            bytes.get_index(offset + 1),
            bytes.get_index(offset + 2),
            bytes.get_index(offset + 3),
        ])
    };
    let width = read_u32(0);
    let height = read_u32(4);
    let sequence = u64::from(read_u32(8)) | (u64::from(read_u32(12)) << 32);
    let pixel_len = width.checked_mul(height)?.checked_mul(4)?;
    if bytes.length() != HEADER.checked_add(pixel_len)? {
        return None;
    }
    let window = web_sys::window()?;
    let document = window.document()?;
    let canvas: web_sys::HtmlCanvasElement = document
        .get_element_by_id(canvas_id)
        .and_then(|el| el.dyn_into().ok())?;
    if canvas.width() != width || canvas.height() != height {
        canvas.set_width(width);
        canvas.set_height(height);
    }
    let buffer: JsValue = bytes.buffer().into();
    let pixels = js_sys::Uint8ClampedArray::new_with_byte_offset_and_length(
        &buffer,
        bytes.byte_offset() + HEADER,
        pixel_len,
    );
    let img = match web_sys::ImageData::new_with_js_u8_clamped_array_and_sh(&pixels, width, height)
    {
        Ok(d) => d,
        Err(_) => return None,
    };
    let ctx = match canvas.get_context("2d") {
        Ok(Some(v)) => v,
        _ => return None,
    };
    let ctx: web_sys::CanvasRenderingContext2d = match ctx.dyn_into() {
        Ok(c) => c,
        Err(_) => return None,
    };
    ctx.put_image_data(&img, 0.0, 0.0).ok()?;
    Some(sequence)
}
