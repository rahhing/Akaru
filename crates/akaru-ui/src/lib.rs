slint::include_modules!();

impl DownloadPhase {
    pub fn unfinished(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}
