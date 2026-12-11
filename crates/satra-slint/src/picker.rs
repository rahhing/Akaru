use std::path::PathBuf;

use ashpd::desktop::file_chooser::{FileFilter, SelectedFiles};

#[derive(Debug, thiserror::Error)]
pub enum PickerError {
    #[error("the file chooser is unavailable")]
    Portal(#[from] ashpd::Error),
    #[error("the chosen location {0} is not a local file")]
    NotLocal(String),
}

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

pub async fn folder() -> Result<Option<PathBuf>, PickerError> {
    let request = SelectedFiles::open_file()
        .title("Choose a media folder")
        .accept_label("Add folder")
        .modal(true)
        .multiple(false)
        .directory(true)
        .send()
        .await?;

    first_path(request.response())
}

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

fn local_path(uri: &str) -> Result<PathBuf, PickerError> {
    url::Url::parse(uri)
        .ok()
        .filter(|url| url.scheme() == "file")
        .and_then(|url| url.to_file_path().ok())
        .ok_or_else(|| PickerError::NotLocal(uri.to_owned()))
}

#[cfg(test)]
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
