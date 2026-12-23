slint::include_modules!();

pub const LABEL_FONT: &[u8] = include_bytes!("../ui/assets/fonts/Inter-SemiBold.ttf");

impl DownloadPhase {
    pub fn unfinished(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}
