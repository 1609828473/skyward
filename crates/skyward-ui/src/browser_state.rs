//! Browser protocol state adapted from skyward-mikona (GPL-3.0-or-later).
use std::sync::Arc;

pub const VIEW_WIDTH: i32 = 360;
pub const VIEW_HEIGHT: i32 = 700;
pub const FRAME_WIDTH: u32 = 1080;
pub const FRAME_HEIGHT: u32 = 2100;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum BrowserPhase {
    #[default]
    Idle,
    Checking,
    Downloading { done: u64, total: u64 },
    Unpacking { done: u64, total: u64 },
    Starting,
    Ready,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserCmd {
    Open(String),
    Back,
    Forward,
    Reload,
    Stop,
    TouchDown(i32, i32),
    TouchMove(i32, i32),
    TouchUp(i32, i32),
    Key(u32),
    CancelDownload(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserDownloadStatus {
    Downloading,
    Finished,
    Failed(String),
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserDownload {
    pub id: u32,
    pub name: String,
    pub percent: u8,
    pub received_kib: u64,
    pub total_kib: u64,
    pub status: BrowserDownloadStatus,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct BrowserState {
    pub phase: BrowserPhase,
    pub url: String,
    pub url_draft: String,
    pub editing_url: bool,
    pub web_keyboard: bool,
    pub touch: Option<(i32, i32)>,
    pub progress: u8,
    pub can_back: bool,
    pub can_forward: bool,
    pub error: Option<String>,
    pub frame: Option<Arc<Vec<u8>>>,
    pub downloads: Vec<BrowserDownload>,
}

impl BrowserState {
    pub fn reset_session(&mut self) {
        self.phase = BrowserPhase::Idle;
        self.url.clear();
        self.url_draft.clear();
        self.editing_url = false;
        self.web_keyboard = false;
        self.progress = 0;
        self.can_back = false;
        self.can_forward = false;
        self.error = None;
        self.frame = None;
        for d in &mut self.downloads {
            if matches!(d.status, BrowserDownloadStatus::Downloading) {
                d.status = BrowserDownloadStatus::Cancelled;
            }
        }
    }

    pub fn active_downloads(&self) -> usize {
        self.downloads.iter().filter(|d| matches!(d.status, BrowserDownloadStatus::Downloading)).count()
    }

    pub fn has_clearable_downloads(&self) -> bool {
        self.downloads.iter().any(|d| !matches!(d.status, BrowserDownloadStatus::Downloading))
    }

    pub fn keyboard_open(&self) -> bool {
        self.editing_url || self.web_keyboard
    }
}


/// Convert panel coordinates to the WebKit worker's fixed logical viewport.
pub fn viewport_point(width: f32, top: f32, full_height: f32, x: f32, y: f32) -> (i32, i32) {
    let x = (x / width.max(1.0)).clamp(0.0, 0.999);
    let y = ((y - top) / full_height.max(1.0)).clamp(0.0, 0.999);
    ((x * VIEW_WIDTH as f32) as i32, (y * VIEW_HEIGHT as f32) as i32)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn screen_coordinates_are_scaled_and_clamped() {
        assert_eq!(viewport_point(1200.0, 200.0, 2300.0, 600.0, 1350.0), (180, 350));
        assert_eq!(viewport_point(1200.0, 200.0, 2300.0, -20.0, -20.0), (0, 0));
        assert_eq!(viewport_point(1200.0, 200.0, 2300.0, 1500.0, 3000.0), (359, 699));
    }
}
