//! Live camera-only looks. These are baked into the camera media, not the screen.
use crate::VideoAdjustments;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraFilter {
    #[default]
    Original,
    Natural,
    Warm,
    Cool,
    Vivid,
    Monochrome,
}
impl CameraFilter {
    pub const ALL: [(Self, &'static str); 6] = [
        (Self::Original, "Original"),
        (Self::Natural, "Natural"),
        (Self::Warm, "Warm"),
        (Self::Cool, "Cool"),
        (Self::Vivid, "Vivid"),
        (Self::Monochrome, "Monochrome"),
    ];
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CameraPicture {
    pub filter: CameraFilter,
    pub exposure: i16,
    pub brightness: i16,
    pub contrast: i16,
    pub saturation: i16,
    pub warmth: i16,
    pub sharpness: i16,
}
impl CameraPicture {
    pub fn valid(self) -> bool {
        [
            self.exposure,
            self.brightness,
            self.contrast,
            self.saturation,
            self.warmth,
        ]
        .into_iter()
        .all(|v| (-100..=100).contains(&v))
            && (0..=100).contains(&self.sharpness)
    }
    pub fn neutral(self) -> bool {
        self == Self::default()
    }
    pub fn adjustments(self) -> VideoAdjustments {
        let mut settings = VideoAdjustments::default();
        match self.filter {
            CameraFilter::Original => {}
            CameraFilter::Natural => {
                settings.contrast = 6;
                settings.saturation = 6;
                settings.brightness = 4;
            }
            CameraFilter::Warm => {
                settings.warmth = 25;
                settings.saturation = 8;
            }
            CameraFilter::Cool => {
                settings.warmth = -25;
                settings.saturation = 8;
            }
            CameraFilter::Vivid => {
                settings.contrast = 15;
                settings.saturation = 20;
            }
            CameraFilter::Monochrome => settings.saturation = -100,
        }
        settings.exposure = self.exposure;
        settings.brightness = (settings.brightness + self.brightness).clamp(-100, 100);
        settings.contrast = (settings.contrast + self.contrast).clamp(-100, 100);
        // Monochrome remains monochrome even when another slider is adjusted.
        if self.filter != CameraFilter::Monochrome {
            settings.saturation = (settings.saturation + self.saturation).clamp(-100, 100);
        }
        settings.warmth = (settings.warmth + self.warmth).clamp(-100, 100);
        settings.sharpness = self.sharpness;
        settings
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_preferences_are_neutral_and_unknown_or_invalid_options_are_rejected() {
        let old: CameraPicture = serde_json::from_str("{}").unwrap();
        assert!(old.neutral());
        assert!(old.valid());
        assert!(serde_json::from_str::<CameraPicture>(r#"{"filter":"unknown"}"#).is_err());
        assert!(serde_json::from_str::<CameraPicture>(r#"{"typo":5}"#).is_err());
        for value in [-101, 101] {
            assert!(
                !CameraPicture {
                    exposure: value,
                    ..old
                }
                .valid()
            );
        }
        assert!(
            !CameraPicture {
                sharpness: -1,
                ..old
            }
            .valid()
        );
        assert!(
            !CameraPicture {
                sharpness: 101,
                ..old
            }
            .valid()
        );
    }
    #[test]
    fn filters_and_manual_adjustments_round_trip_and_stay_bounded() {
        for (filter, _) in CameraFilter::ALL {
            let picture = CameraPicture {
                filter,
                exposure: 100,
                contrast: 100,
                warmth: -100,
                ..Default::default()
            };
            assert!(picture.valid());
            assert!(picture.adjustments().valid());
            assert_eq!(
                serde_json::from_slice::<CameraPicture>(&serde_json::to_vec(&picture).unwrap())
                    .unwrap(),
                picture
            );
            if filter != CameraFilter::Original {
                assert_ne!(
                    CameraPicture {
                        filter,
                        ..Default::default()
                    }
                    .adjustments(),
                    VideoAdjustments::default()
                );
            }
        }
    }
}
