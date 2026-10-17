use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementDesign {
    pub kind: String,
    pub text: Option<String>,
    pub font_family: String,
    #[serde(default = "default_element_text_size")]
    pub text_size_percent: u16,
    #[serde(default)]
    pub text_style: ElementTextStyle,
    /// Visible artwork bounds as fractions of its vector canvas (0..10_000).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[u16; 4]>,
}

pub fn default_element_text_size() -> u16 {
    100
}

/// Vector text styling; baked into the shared SVG used by preview and export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ElementTextStyle {
    pub font_size: u16,
    pub weight: u16,
    pub italic: bool,
    pub alignment: String,
    pub vertical_alignment: String,
    pub line_height_percent: u16,
    pub letter_spacing: i16,
    pub color_rgb: u32,
    pub effect: String,
}
impl Default for ElementTextStyle {
    fn default() -> Self {
        Self {
            font_size: 76,
            weight: 700,
            italic: false,
            alignment: "center".into(),
            vertical_alignment: "middle".into(),
            line_height_percent: 120,
            letter_spacing: 0,
            color_rgb: 0xffffff,
            effect: "outline".into(),
        }
    }
}
impl ElementTextStyle {
    pub fn is_valid(&self) -> bool {
        (8..=160).contains(&self.font_size)
            && matches!(self.weight, 400 | 500 | 600 | 700 | 800)
            && matches!(self.alignment.as_str(), "left" | "center" | "right")
            && matches!(
                self.vertical_alignment.as_str(),
                "top" | "middle" | "bottom"
            )
            && (80..=240).contains(&self.line_height_percent)
            && (-5..=30).contains(&self.letter_spacing)
            && self.color_rgb <= 0xffffff
            && matches!(self.effect.as_str(), "none" | "outline" | "shadow")
    }
}
