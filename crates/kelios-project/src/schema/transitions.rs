use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipTransition {
    pub kind: TransitionKind,
    pub duration_ticks: u64,
    /// Unrounded duration at 1×, captured on the first whole-track speed edit.
    /// Optional for backwards compatibility; clip-only speed does not alter it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_base_duration_ticks: Option<u64>,
    /// A separate endpoint-held interval after the outgoing clip.
    /// Kept only for old-schema conversion and compatibility. The editor now
    /// creates centered, duration-preserving effects with this set to false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inserted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    // Retired saved Erase effects load as Overlap without dropping their interval.
    #[serde(alias = "erase")]
    Fade,
    DipToBlack,
    SlideLeft,
    WhiteFlash,
    Blur,
    Gauss,
    MoveRight,
    MoveUp,
    MoveDown,
    SwipeLeft,
    SwipeRight,
    SwipeUp,
    SwipeDown,
    ZoomIn,
    ZoomOut,
    SwirlIn,
    SwirlOut,
}

impl TransitionKind {
    pub const ALL: [Self; 17] = [
        Self::Fade,
        Self::DipToBlack,
        Self::WhiteFlash,
        Self::Blur,
        Self::Gauss,
        Self::SlideLeft,
        Self::MoveRight,
        Self::MoveUp,
        Self::MoveDown,
        Self::SwipeLeft,
        Self::SwipeRight,
        Self::SwipeUp,
        Self::SwipeDown,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::SwirlIn,
        Self::SwirlOut,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Self::Fade => "fade",
            Self::DipToBlack => "dip_to_black",
            Self::SlideLeft => "slide_left",
            Self::WhiteFlash => "white_flash",
            Self::Blur => "blur",
            Self::Gauss => "gauss",
            Self::MoveRight => "move_right",
            Self::MoveUp => "move_up",
            Self::MoveDown => "move_down",
            Self::SwipeLeft => "swipe_left",
            Self::SwipeRight => "swipe_right",
            Self::SwipeUp => "swipe_up",
            Self::SwipeDown => "swipe_down",
            Self::ZoomIn => "zoom_in",
            Self::ZoomOut => "zoom_out",
            Self::SwirlIn => "swirl_in",
            Self::SwirlOut => "swirl_out",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Fade => "Overlap",
            Self::DipToBlack => "Black Flash",
            Self::SlideLeft => "Move Left",
            Self::WhiteFlash => "White Flash",
            Self::Blur => "Blur",
            Self::Gauss => "Gauss",
            Self::MoveRight => "Move Right",
            Self::MoveUp => "Move Up",
            Self::MoveDown => "Move Down",
            Self::SwipeLeft => "Swipe Left",
            Self::SwipeRight => "Swipe Right",
            Self::SwipeUp => "Swipe Up",
            Self::SwipeDown => "Swipe Down",
            Self::ZoomIn => "Zoom In",
            Self::ZoomOut => "Zoom Out",
            Self::SwirlIn => "Swirl In",
            Self::SwirlOut => "Swirl Out",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::Fade => "Blend the clips together",
            Self::DipToBlack => "Pass through black",
            Self::WhiteFlash => "Pass through white",
            Self::Blur => "Fade through a centered soft blur",
            Self::Gauss => "Fade through a centered Gaussian blur",
            Self::SlideLeft | Self::MoveRight | Self::MoveUp | Self::MoveDown => {
                "Push both clips in this direction"
            }
            Self::SwipeLeft | Self::SwipeRight | Self::SwipeUp | Self::SwipeDown => {
                "Wipe across the outgoing clip"
            }
            Self::ZoomIn => "Blend while zooming in",
            Self::ZoomOut => "Blend while zooming out",
            Self::SwirlIn => "Twist inward into the next clip",
            Self::SwirlOut => "Twist outward into the next clip",
        }
    }
}
