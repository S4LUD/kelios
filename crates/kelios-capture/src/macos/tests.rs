use super::*;

const RETINA_DISPLAY: CaptureRect = CaptureRect {
    x: 0,
    y: 0,
    width: 1728,
    height: 1117,
};

#[test]
fn full_display_uses_the_entire_retina_image() {
    let target = CaptureTarget::Display {
        handle: 1,
        bounds: RETINA_DISPLAY,
    };
    assert_eq!(
        display_pixel_crop(&target, RETINA_DISPLAY, 3456, 2234).unwrap(),
        (0, 0, 3456, 2234)
    );
}

#[test]
fn region_coordinates_are_scaled_from_points_to_retina_pixels() {
    let target = CaptureTarget::Region {
        display_handle: 1,
        display_bounds: RETINA_DISPLAY,
        region: CaptureRect {
            x: 100,
            y: 75,
            width: 640,
            height: 360,
        },
    };
    assert_eq!(
        display_pixel_crop(&target, RETINA_DISPLAY, 3456, 2234).unwrap(),
        (200, 150, 1280, 720)
    );
}

#[test]
fn refresh_rates_are_rounded_and_validated() {
    assert_eq!(rounded_refresh_hz(59.94), Some(60));
    assert_eq!(rounded_refresh_hz(120.0), Some(120));
    assert_eq!(rounded_refresh_hz(0.0), None);
    assert_eq!(rounded_refresh_hz(f64::NAN), None);
    assert_eq!(rounded_refresh_hz(300.0), None);
}
