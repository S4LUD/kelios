//! Straight-alpha camera pixels; interpolate premultiplied to avoid dark edges.
use crate::CamFrame;
pub(crate) fn resize(frame: &CamFrame, width: u32, height: u32) -> Option<CamFrame> {
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return None;
    }
    let mut data = frame.data.to_vec();
    for pixel in data.chunks_exact_mut(4) {
        let a = u16::from(pixel[3]);
        for c in 0..3 {
            pixel[c] = ((u16::from(pixel[c]) * a + 127) / 255) as u8;
        }
    }
    let source = image::RgbaImage::from_raw(frame.width, frame.height, data)?;
    let ratio = f64::from(width) / f64::from(height);
    let (cw, ch) = if f64::from(frame.width) / f64::from(frame.height) > ratio {
        (
            (f64::from(frame.height) * ratio).round().max(1.0) as u32,
            frame.height,
        )
    } else {
        (
            frame.width,
            (f64::from(frame.width) / ratio).round().max(1.0) as u32,
        )
    };
    let cropped = image::imageops::crop_imm(
        &source,
        (frame.width - cw) / 2,
        (frame.height - ch) / 2,
        cw,
        ch,
    )
    .to_image();
    let mut data = image::imageops::resize(
        &cropped,
        width,
        height,
        image::imageops::FilterType::Triangle,
    )
    .into_raw();
    for pixel in data.chunks_exact_mut(4) {
        let a = u32::from(pixel[3]);
        if a == 0 {
            pixel.fill(0);
        } else {
            for c in 0..3 {
                pixel[c] = ((u32::from(pixel[c]) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    Some(CamFrame {
        data: data.into(),
        width,
        height,
        sequence: frame.sequence,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resize_keeps_alpha_and_avoids_black_fringe() {
        let source = CamFrame {
            data: vec![0, 0, 255, 255, 0, 0, 0, 0].into(),
            width: 2,
            height: 1,
            sequence: 3,
        };
        let output = resize(&source, 4, 2).unwrap();
        assert!(output.data.chunks_exact(4).any(|p| p[3] == 0));
        assert!(output.data.chunks_exact(4).any(|p| p[3] > 0 && p[3] < 255));
        for p in output.data.chunks_exact(4).filter(|p| p[3] > 0) {
            assert_eq!(p[2], 255);
        }
    }
}
