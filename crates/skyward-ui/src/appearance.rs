//! Wallpaper preferences and edit transactions; no device I/O.
use serde::{Deserialize, Serialize};
use std::path::{Component, Path};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub directory: String,
    /// Background theme-colour overlay, 0..=100 percent.
    pub overlay: u8,
    /// Card background opacity, independent of text/icons.
    pub card_opacity: u8,
    /// Wallpaper-only blur radius at the bounded working resolution.
    pub blur: u8,
}
impl Default for Appearance {
    fn default() -> Self {
        Self { directory: "/sdcard/Skyward/wallpaper".into(), overlay: 55, card_opacity: 90, blur: 0 }
    }
}
impl Appearance {
    pub fn valid_directory(value: &str) -> bool {
        if value.is_empty() || value.len() > 4096 || value.chars().any(char::is_control) { return false; }
        let p = Path::new(value);
        p.is_absolute() && p.components().all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
    }
    pub fn normalized(mut self) -> Self {
        let defaults = Self::default();
        if !Self::valid_directory(&self.directory) { self.directory = defaults.directory; }
        self.overlay = self.overlay.min(100);
        self.card_opacity = self.card_opacity.min(100);
        self.blur = self.blur.min(24);
        self
    }
    /// Reset appearance parameters without forgetting the chosen photo folder.
    pub fn reset_parameters(&mut self) {
        let directory = self.directory.clone();
        *self = Self { directory, ..Self::default() };
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editing {
    original: Appearance,
    pub draft: Appearance,
}
impl Editing {
    pub fn begin(saved: &Appearance) -> Self {
        Self { original: saved.clone(), draft: saved.clone() }
    }
    pub fn save(self) -> Appearance { self.draft.normalized() }
    pub fn cancel(self) -> Appearance { self.original }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_settings_and_partial_settings_keep_defaults() {
        let empty: Appearance = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, Appearance::default());
        let partial: Appearance = serde_json::from_str(r#"{"overlay":20}"#).unwrap();
        assert_eq!(partial.overlay, 20);
        assert_eq!(partial.directory, empty.directory);
    }
    #[test]
    fn saved_folder_and_parameters_round_trip() {
        let saved = Appearance { directory: "/sdcard/Pictures/壁纸".into(), overlay: 30, card_opacity: 70, blur: 8 };
        let restored: Appearance = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        assert_eq!(restored, saved);
    }
    #[test]
    fn cancellation_discards_preview_changes() {
        let saved = Appearance::default();
        let mut edit = Editing::begin(&saved);
        edit.draft.overlay = 10;
        edit.draft.directory = "/sdcard/Pictures".into();
        assert_eq!(edit.cancel(), saved);
    }
    #[test]
    fn reset_preserves_folder_and_save_checks_bounds() {
        let saved = Appearance { directory: "/sdcard/Pictures".into(), ..Appearance::default() };
        let mut edit = Editing::begin(&saved);
        edit.draft.blur = 20;
        edit.draft.reset_parameters();
        assert_eq!(edit.draft, saved);
        edit.draft.overlay = 255;
        edit.draft.card_opacity = 255;
        edit.draft.blur = 255;
        let result = edit.save();
        assert_eq!((result.overlay, result.card_opacity, result.blur), (100, 100, 24));
    }
    #[test]
    fn folders_reject_relative_parent_and_control_characters() {
        for bad in ["", "Pictures", "/sdcard/../data", "/sdcard/a\nb"] {
            assert!(!Appearance::valid_directory(bad), "{bad:?}");
        }
        assert!(Appearance::valid_directory("/sdcard/My Pictures/壁纸"));
    }
}
