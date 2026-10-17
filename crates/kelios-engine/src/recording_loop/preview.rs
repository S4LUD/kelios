use super::*;

pub(crate) fn make_recording_preview(
    bgra: &[u8],
    source_width: u32,
    source_height: u32,
    sequence: u64,
) -> Option<RecordingPreviewFrame> {
    const MAX_WIDTH: u32 = 1280;
    const MAX_HEIGHT: u32 = 720;
    let expected_len = usize::try_from(source_width)
        .ok()?
        .checked_mul(usize::try_from(source_height).ok()?)?
        .checked_mul(4)?;
    if source_width == 0 || source_height == 0 || bgra.len() != expected_len {
        return None;
    }
    let scale = (MAX_WIDTH as f64 / source_width as f64)
        .min(MAX_HEIGHT as f64 / source_height as f64)
        .min(1.0);
    let width = (source_width as f64 * scale).round().max(1.0) as u32;
    let height = (source_height as f64 * scale).round().max(1.0) as u32;
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    let source_columns = (0..width)
        .map(|x| (u64::from(x) * u64::from(source_width) / u64::from(width)) as usize * 4)
        .collect::<Vec<_>>();
    for y in 0..height {
        let source_y = (u64::from(y) * u64::from(source_height) / u64::from(height)) as usize;
        let source_row = source_y * source_width as usize * 4;
        let destination_row = y as usize * width as usize * 4;
        for (x, source_column) in source_columns.iter().copied().enumerate() {
            let source_index = source_row + source_column;
            let destination_index = destination_row + x * 4;
            rgba[destination_index] = bgra[source_index + 2];
            rgba[destination_index + 1] = bgra[source_index + 1];
            rgba[destination_index + 2] = bgra[source_index];
            rgba[destination_index + 3] = bgra[source_index + 3];
        }
    }
    Some(RecordingPreviewFrame {
        data: Arc::from(rgba),
        width,
        height,
        sequence,
        bgra: false,
    })
}

pub(super) fn make_native_recording_preview(
    bgra: &[u8],
    width: u32,
    height: u32,
    sequence: u64,
) -> Option<RecordingPreviewFrame> {
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) * 4 != bgra.len() as u64 {
        return None;
    }
    Some(RecordingPreviewFrame {
        data: Arc::from(bgra),
        width,
        height,
        sequence,
        bgra: true,
    })
}
