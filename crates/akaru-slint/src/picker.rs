use std::path::PathBuf;

#[cfg(target_os = "linux")]
use ashpd::desktop::file_chooser::{FileFilter, SelectedFiles};

#[derive(Debug, thiserror::Error)]
pub enum PickerError {
    #[cfg(target_os = "linux")]
    #[error("couldn’t open the file window. Try again")]
    Portal(#[from] ashpd::Error),
    #[cfg(target_os = "linux")]
    #[error("choose something on this device")]
    NotLocal(String),
    #[cfg(mobile)]
    #[error("choosing files isn’t possible on this device yet")]
    Unavailable,
}

#[cfg(mobile)]
pub async fn picture() -> Result<Option<PathBuf>, PickerError> {
    Err(PickerError::Unavailable)
}

#[cfg(mobile)]
pub async fn choose_folder(_title: &str) -> Result<Option<PathBuf>, PickerError> {
    Err(PickerError::Unavailable)
}

#[cfg(mobile)]
pub async fn settings_file() -> Result<Option<PathBuf>, PickerError> {
    Err(PickerError::Unavailable)
}

#[cfg(mobile)]
pub async fn settings_destination(_name: &str) -> Result<Option<PathBuf>, PickerError> {
    Err(PickerError::Unavailable)
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub async fn picture() -> Result<Option<PathBuf>, PickerError> {
    Ok(rfd::AsyncFileDialog::new()
        .set_title("Choose a profile picture")
        .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
        .pick_file()
        .await
        .map(|file| file.path().to_owned()))
}

pub async fn folder() -> Result<Option<PathBuf>, PickerError> {
    choose_folder("Choose a media folder").await
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub async fn choose_folder(title: &str) -> Result<Option<PathBuf>, PickerError> {
    Ok(rfd::AsyncFileDialog::new()
        .set_title(title)
        .pick_folder()
        .await
        .map(|folder| folder.path().to_owned()))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub async fn settings_file() -> Result<Option<PathBuf>, PickerError> {
    Ok(rfd::AsyncFileDialog::new()
        .set_title("Import settings")
        .add_filter("Akaru settings", &["json"])
        .pick_file()
        .await
        .map(|file| file.path().to_owned()))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub async fn settings_destination(name: &str) -> Result<Option<PathBuf>, PickerError> {
    Ok(rfd::AsyncFileDialog::new()
        .set_title("Export settings")
        .add_filter("Akaru settings", &["json"])
        .set_file_name(name)
        .save_file()
        .await
        .map(|file| file.path().to_owned()))
}

#[cfg(target_os = "linux")]
pub async fn picture() -> Result<Option<PathBuf>, PickerError> {
    let images = FileFilter::new("Images")
        .mimetype("image/png")
        .mimetype("image/jpeg")
        .mimetype("image/webp");
    let request = SelectedFiles::open_file()
        .title("Choose a profile picture")
        .accept_label("Use picture")
        .modal(true)
        .multiple(false)
        .filter(images)
        .send()
        .await?;

    first_path(request.response())
}

#[cfg(target_os = "linux")]
pub async fn choose_folder(title: &str) -> Result<Option<PathBuf>, PickerError> {
    let request = SelectedFiles::open_file()
        .title(title)
        .accept_label("Add folder")
        .modal(true)
        .multiple(false)
        .directory(true)
        .send()
        .await?;

    first_path(request.response())
}

#[cfg(target_os = "linux")]
pub async fn settings_file() -> Result<Option<PathBuf>, PickerError> {
    let request = SelectedFiles::open_file()
        .title("Import settings")
        .accept_label("Import")
        .modal(true)
        .multiple(false)
        .filter(FileFilter::new("Akaru settings").mimetype("application/json"))
        .send()
        .await?;

    first_path(request.response())
}

#[cfg(target_os = "linux")]
pub async fn settings_destination(name: &str) -> Result<Option<PathBuf>, PickerError> {
    let request = SelectedFiles::save_file()
        .title("Export settings")
        .accept_label("Export")
        .modal(true)
        .current_name(name)
        .filter(FileFilter::new("Akaru settings").mimetype("application/json"))
        .send()
        .await?;

    first_path(request.response())
}

#[cfg(target_os = "linux")]
fn first_path(
    response: Result<SelectedFiles, ashpd::Error>,
) -> Result<Option<PathBuf>, PickerError> {
    let files = match response {
        Ok(files) => files,
        Err(ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled)) => return Ok(None),
        Err(error) => return Err(error.into()),
    };

    files
        .uris()
        .first()
        .map(|uri| local_path(uri.as_str()))
        .transpose()
}

#[cfg(target_os = "linux")]
fn local_path(uri: &str) -> Result<PathBuf, PickerError> {
    url::Url::parse(uri)
        .ok()
        .filter(|url| url.scheme() == "file")
        .and_then(|url| url.to_file_path().ok())
        .ok_or_else(|| PickerError::NotLocal(uri.to_owned()))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::path::PathBuf;

    use super::{PickerError, local_path};

    #[test]
    fn only_local_files_are_accepted() {
        assert_eq!(
            local_path("file:///home/me/Pictures/cat%20face.png").unwrap(),
            PathBuf::from("/home/me/Pictures/cat face.png")
        );
        assert!(matches!(
            local_path("https://example.org/cat.png"),
            Err(PickerError::NotLocal(_))
        ));
    }
}
