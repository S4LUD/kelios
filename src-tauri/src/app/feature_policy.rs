//! Local capabilities. Kelios does not require activation or an account.
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FeatureAccess {
    pub high_export: bool,
    pub source_export: bool,
    pub smart_zoom: bool,
    pub advanced_cursor: bool,
    pub advanced_camera: bool,
    pub ai_editing: bool,
}
impl Default for FeatureAccess {
    fn default() -> Self {
        Self { high_export: true, source_export: true, smart_zoom: true,
            advanced_cursor: true, advanced_camera: true, ai_editing: true }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature { HighExport, SourceExport, SmartZoom, AdvancedCursor, AdvancedCamera, AiEditing, CreatorTools }
impl FeatureAccess {
    #[cfg(test)]
    pub fn allows(self, _feature: Feature) -> bool { true }
    pub fn require(self, _feature: Feature) -> Result<(), &'static str> { Ok(()) }
}
pub fn required_editor_feature(_operation: &kelios_project::EditOperation) -> Option<Feature> { None }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_capability_is_available_without_activation() {
        let access = FeatureAccess::default();
        assert!(access.high_export && access.source_export && access.smart_zoom
            && access.advanced_cursor && access.advanced_camera && access.ai_editing);
        for feature in [Feature::HighExport, Feature::SourceExport, Feature::SmartZoom,
            Feature::AdvancedCursor, Feature::AdvancedCamera, Feature::AiEditing, Feature::CreatorTools] {
            assert!(access.allows(feature));
            assert!(access.require(feature).is_ok());
        }
    }
}
