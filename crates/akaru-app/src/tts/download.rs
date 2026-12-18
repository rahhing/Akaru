use std::{
    collections::{HashMap, hash_map::Entry},
    fmt::Write,
    io,
    path::Path,
    time::Duration,
};

use akaru_downloads::{DiskSpaceProbe, StatvfsProbe};
use akaru_net::{ClientProfile, FetchRequest, FetchStreamResponse, RedirectMode, ScopedClient};
use akaru_tts::{InstallState, ModelFile, ModelId, ModelSpec, ModelStore, TtsError};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use tokio::{
    fs::{self, File},
    io::{AsyncReadExt, AsyncWriteExt},
    sync::watch,
};
use url::Url;

use super::TtsServiceError as Error;

#[derive(Default)]
pub(super) struct Downloads(Mutex<HashMap<ModelId, watch::Sender<()>>>);

pub(super) struct Lease<'a> {
    downloads: &'a Downloads,
    id: ModelId,
    cancellation: watch::Receiver<()>,
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        self.downloads.0.lock().remove(&self.id);
    }
}

impl Downloads {
    pub(super) fn reserve(&self, id: ModelId) -> Result<Lease<'_>, Error> {
        let mut active = self.0.lock();

        let Entry::Vacant(slot) = active.entry(id) else {
            return Err(Error::Busy(id));
        };
        let (sender, cancellation) = watch::channel(());

        slot.insert(sender);

        Ok(Lease {
            downloads: self,
            id,
            cancellation,
        })
    }

    pub(super) fn cancel(&self, id: ModelId) {
        if let Some(sender) = self.0.lock().get(&id) {
            sender.send_replace(());
        }
    }

    pub(super) async fn install(
        &self,
        store: &ModelStore,
        spec: &ModelSpec,
        progress: &(dyn Fn(u64, u64) + Sync),
    ) -> Result<(), Error> {
        let mut lease = self.reserve(spec.id)?;

        if !spec.has_pinned_files() {
            return Err(Error::Unavailable);
        }

        let available = StatvfsProbe.available_bytes(&store.directory(spec.id))?;
        let client = ScopedClient::public_uncredentialed(ClientProfile {
            request_timeout: Duration::from_secs(24 * 60 * 60),
            ..ClientProfile::default()
        })?;

        Download {
            store,
            spec,
            client,
            progress,
            cancellation: &mut lease.cancellation,
            #[cfg(test)]
            origin: None,
        }
        .run(available)
        .await
    }
}

struct Download<'a> {
    store: &'a ModelStore,
    spec: &'a ModelSpec,
    client: ScopedClient,
    progress: &'a (dyn Fn(u64, u64) + Sync),
    cancellation: &'a mut watch::Receiver<()>,
    #[cfg(test)]
    origin: Option<String>,
}

impl Download<'_> {
    fn check_cancelled(&self) -> Result<(), Error> {
        if self.cancellation.has_changed().unwrap_or(true) {
            return Err(Error::Cancelled);
        }

        Ok(())
    }

    async fn run(&mut self, available: u64) -> Result<(), Error> {
        let total = self.spec.download_bytes();
        let mut done = match self.store.state(self.spec) {
            InstallState::Installed => {
                (self.progress)(total, total);
                return Ok(());
            }
            InstallState::Partial { downloaded, .. } => downloaded,
            InstallState::Missing => 0,
        };

        let needed = total - done;

        if needed > available {
            return Err(Error::InsufficientSpace { needed, available });
        }

        let directory = self.store.directory(self.spec.id);
        let marker = directory.join(".verified");
        let pending = directory.join(".verified.part");

        fs::create_dir_all(&directory).await?;
        remove_if_present(&marker).await?;
        (self.progress)(done, total);

        for file in self.spec.files {
            self.check_cancelled()?;

            let target = directory.join(file.path);
            let partial = self.store.partial(self.spec.id, file);

            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).await?;
            }

            if regular_size(&target).await? == Some(file.bytes) {
                let hash = self.rehash(&target).await?;

                verify(file, &target, hash).await?;
                remove_if_present(&partial).await?;
                continue;
            }

            remove_if_present(&target).await?;

            let hash = self.transfer(file, &partial, &mut done, total).await?;

            verify(file, &partial, hash).await?;
            fs::rename(&partial, &target).await?;
        }

        self.check_cancelled()?;
        remove_if_present(&pending).await?;

        let mut stamp = File::create_new(&pending).await?;

        stamp.write_all(self.spec.revision.as_bytes()).await?;
        stamp.flush().await?;
        drop(stamp);
        self.check_cancelled()?;
        fs::rename(pending, marker).await?;

        Ok(())
    }

    async fn transfer(
        &mut self,
        file: &ModelFile,
        partial: &Path,
        done: &mut u64,
        total: u64,
    ) -> Result<Sha256, Error> {
        let mut offset = regular_size(partial).await?.unwrap_or_default();

        if offset > file.bytes {
            fs::remove_file(partial).await?;
            offset = 0;
        }

        let mut hash = if offset == 0 {
            Sha256::new()
        } else {
            self.rehash(partial).await?
        };

        if offset < file.bytes {
            let mut response = self.fetch(file, offset).await?;

            if response.status == 200 && offset != 0 {
                *done -= offset;
                offset = 0;
                hash = Sha256::new();
                (self.progress)(*done, total);
            }

            let mut output = if offset == 0 {
                File::create(partial).await?
            } else {
                File::options().append(true).open(partial).await?
            };

            let result = loop {
                let chunk = tokio::select! {
                    biased;
                    _ = self.cancellation.changed() => break Err(Error::Cancelled),
                    _ = tokio::time::sleep(Duration::from_secs(60)) => break Err(Error::Timeout),
                    result = response.chunk() => match result {
                        Ok(chunk) => chunk,
                        Err(error) => break Err(error.into()),
                    },
                };
                let Some(chunk) = chunk else { break Ok(()) };

                offset += chunk.len() as u64;
                if offset > file.bytes {
                    break Err(Error::Length {
                        file: file.path,
                        expected: file.bytes,
                        received: offset,
                    });
                }

                output.write_all(&chunk).await?;
                hash.update(&chunk);
                *done += chunk.len() as u64;
                (self.progress)(*done, total);
            };

            output.flush().await?;
            result?;

            if offset != file.bytes {
                return Err(Error::Length {
                    file: file.path,
                    expected: file.bytes,
                    received: offset,
                });
            }
        }

        Ok(hash)
    }

    async fn rehash(&self, path: &Path) -> Result<Sha256, Error> {
        let mut input = File::open(path).await?;
        let mut buffer = vec![0; 256 * 1024];
        let mut hash = Sha256::new();

        loop {
            self.check_cancelled()?;

            let read = input.read(&mut buffer).await?;

            if read == 0 {
                return Ok(hash);
            }
            hash.update(&buffer[..read]);
        }
    }

    async fn fetch(&mut self, file: &ModelFile, offset: u64) -> Result<FetchStreamResponse, Error> {
        let mut url = self.spec.file_url(file);

        #[cfg(test)]
        if let Some(origin) = &self.origin {
            url = url.replacen("https://huggingface.co", origin, 1);
        }

        for _ in 0..=self.client.profile().max_redirects {
            let mut request = FetchRequest::get(&url);

            request.redirect = RedirectMode::Manual;
            if offset != 0 {
                request
                    .headers
                    .push(("Range".into(), format!("bytes={offset}-")));
            }

            let response = tokio::select! {
                biased;
                _ = self.cancellation.changed() => return Err(Error::Cancelled),
                _ = tokio::time::sleep(Duration::from_secs(60)) => return Err(Error::Timeout),
                result = self.client.fetch_stream(request) => result?,
            };

            match response.status {
                301 | 302 | 303 | 307 | 308 => {
                    url = redirect(&url, response.header("location").ok_or(Error::Redirect)?)?;
                }
                200 => return Ok(response),
                206 => {
                    let expected = format!("bytes {offset}-{}/{}", file.bytes - 1, file.bytes);

                    if response.header("content-range") != Some(&expected) {
                        return Err(Error::Range {
                            file: file.path,
                            offset,
                        });
                    }
                    return Ok(response);
                }
                status => return Err(Error::Http(status)),
            }
        }

        Err(Error::Redirect)
    }
}

fn redirect(current: &str, location: &str) -> Result<String, Error> {
    let next = Url::parse(current)
        .and_then(|base| base.join(location))
        .map_err(|_| Error::Redirect)?;
    let host = next.host_str().ok_or(Error::Redirect)?;

    if next.scheme() == "https"
        && next.username().is_empty()
        && next.password().is_none()
        && next.port().is_none()
        && (host == "huggingface.co"
            || host.ends_with(".huggingface.co")
            || host.ends_with(".hf.co"))
    {
        Ok(next.into())
    } else {
        Err(Error::Redirect)
    }
}

async fn verify(file: &ModelFile, path: &Path, hash: Sha256) -> Result<(), Error> {
    let mut actual = String::with_capacity(64);

    for byte in hash.finalize() {
        write!(actual, "{byte:02x}").expect("writing to a string cannot fail");
    }

    if !actual.eq_ignore_ascii_case(file.sha256) {
        fs::remove_file(path).await?;
        return Err(TtsError::Checksum {
            file: file.path.to_owned(),
        }
        .into());
    }

    Ok(())
}

async fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

async fn regular_size(path: &Path) -> io::Result<Option<u64>> {
    match fs::symlink_metadata(path).await {
        Ok(metadata) if metadata.is_file() => Ok(Some(metadata.len())),
        Ok(_) => Err(io::ErrorKind::InvalidInput.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests;
