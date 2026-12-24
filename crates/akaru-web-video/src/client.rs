use std::{env, path::PathBuf, process::Stdio, time::Duration};

use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    runtime::Handle,
    time::timeout,
};

use super::{
    Done, Event, Helper, MAX_LINE, Progress, Request, WebLink, WebVideoError as Error,
    WebVideoFound,
};

const MAX_OUTPUT: u64 = 32 * 1024 * 1024;
const FAREWELL: Duration = Duration::from_secs(3);

struct Running(Option<Child>);

impl Drop for Running {
    fn drop(&mut self) {
        let Some(mut child) = self.0.take() else {
            return;
        };

        child.stdin.take();
        if let Ok(runtime) = Handle::try_current() {
            runtime.spawn(async move {
                if timeout(FAREWELL, child.wait()).await.is_err() {
                    let _ = child.start_kill();
                }
            });
        }
    }
}

fn program() -> Option<PathBuf> {
    if let Some(path) = env::var_os("AKARU_YTDLP") {
        return Some(path.into());
    }

    let name = format!("akaru-ytdlp{}", env::consts::EXE_SUFFIX);
    let sibling = env::current_exe()
        .ok()
        .and_then(|path| Some(path.parent()?.to_owned()));
    let bundled = sibling
        .into_iter()
        .flat_map(|dir| [dir.clone(), dir.join("../lib/akaru")]);
    let paths = env::var_os("PATH").unwrap_or_default();

    bundled
        .chain(env::split_paths(&paths).filter(|dir| dir.is_absolute()))
        .map(|dir| dir.join(&name))
        .find(|path| path.is_file())
}

impl Helper {
    pub fn at(program: PathBuf) -> Self {
        Self {
            program: Some(program),
        }
    }

    pub async fn look_up(&self, url: &WebLink) -> Result<WebVideoFound, Error> {
        let request = Request::LookUp { url: url.clone() };
        let event = timeout(
            Duration::from_secs(40),
            self.run(request, |_| Err(Error::InvalidReply)),
        )
        .await
        .map_err(|_| Error::TimedOut)??;

        match event {
            Event::Video(video) if !video.qualities.is_empty() => Ok(WebVideoFound::Video(video)),
            Event::List(list) => Ok(WebVideoFound::List(list)),
            _ => Err(Error::InvalidReply),
        }
    }

    pub async fn download(
        &self,
        request: Request,
        progress: impl FnMut(Progress) -> Result<(), Error>,
    ) -> Result<Done, Error> {
        let Request::Download { ref file, .. } = request else {
            return Err(Error::InvalidReply);
        };
        let target = file.clone();

        match self.run(request, progress).await? {
            Event::Done(done) if done.file == target => Ok(done),
            _ => Err(Error::InvalidReply),
        }
    }

    async fn run(
        &self,
        request: Request,
        progress: impl FnMut(Progress) -> Result<(), Error>,
    ) -> Result<Event, Error> {
        let program = self
            .program
            .clone()
            .or_else(program)
            .ok_or(Error::HelperMissing)?;
        let mut command = Command::new(program);

        command
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for name in [
            "PATH",
            "HOME",
            "LANG",
            "http_proxy",
            "https_proxy",
            "all_proxy",
            "no_proxy",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
            "NO_PROXY",
        ] {
            if let Some(value) = env::var_os(name) {
                command.env(name, value);
            }
        }

        let mut input = serde_json::to_vec(&request).map_err(|_| Error::Disk)?;
        let mut child = command.spawn().map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => Error::HelperMissing,
            _ => Error::StartFailed,
        })?;

        let output = child.stdout.take();
        let mut running = Running(Some(child));

        input.push(b'\n');
        running
            .0
            .as_mut()
            .and_then(|child| child.stdin.as_mut())
            .ok_or(Error::StartFailed)?
            .write_all(&input)
            .await
            .map_err(|_| Error::Stopped)?;

        let reader = BufReader::new(output.ok_or(Error::StartFailed)?);

        read_events(reader, MAX_OUTPUT, progress).await
    }
}

async fn read_events(
    mut reader: impl AsyncBufRead + Unpin,
    mut remaining: u64,
    mut progress: impl FnMut(Progress) -> Result<(), Error>,
) -> Result<Event, Error> {
    let mut line = Vec::new();

    loop {
        line.clear();

        let size = (&mut reader)
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut line)
            .await
            .map_err(|_| Error::Stopped)? as u64;

        if size == 0 {
            return Err(Error::Stopped);
        }
        if size > MAX_LINE || size > remaining {
            return Err(Error::TooLarge);
        }
        remaining -= size;
        if !line.ends_with(b"\n") {
            return Err(Error::InvalidReply);
        }
        match serde_json::from_slice(&line).map_err(|_| Error::InvalidReply)? {
            Event::Progress(update) => progress(update)?,
            Event::Failed { reason } => return Err(reason),
            event => return Ok(event),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::{
        fs, io::ErrorKind, os::unix::fs::PermissionsExt, path::Path, process::Command as Process,
    };

    use tempfile::TempDir;

    use super::*;

    fn link() -> WebLink {
        WebLink::parse("https://example.org/clip").unwrap()
    }

    fn fake(body: &str) -> (TempDir, Helper) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("helper");
        let script = format!("#!/bin/sh\ntest \"$1\" = ready && exit\nread -r request\n{body}\n");

        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        wait_until_written(&path);
        (directory, Helper::at(path))
    }

    fn wait_until_written(script: &Path) {
        while let Err(error) = Process::new(script).arg("ready").status() {
            assert_eq!(error.kind(), ErrorKind::ExecutableFileBusy);
        }
    }

    #[tokio::test]
    async fn lookup_accepts_one_line_and_clears_environment() {
        let (_dir, helper) = fake(
            r#"
test -z "$CARGO_MANIFEST_DIR" || exit 1
test "$request" = '{"type":"look_up","url":"https://example.org/clip"}' || exit 2
echo '{"type":"list","site":"Example","title":"Clips","entries":[],"count":0}'"#,
        );
        let found = helper.look_up(&link()).await.unwrap();

        assert!(matches!(found, WebVideoFound::List(list) if list.title == "Clips"));
    }

    #[tokio::test]
    async fn rejects_invalid_and_oversized_replies() {
        for (body, reason) in [
            ("echo invalid", Error::InvalidReply),
            ("exit 1", Error::Stopped),
            ("head -c 2097153 /dev/zero", Error::TooLarge),
            (
                "echo '{\"type\":\"failed\",\"reason\":\"sign_in\"}'",
                Error::SignIn,
            ),
        ] {
            let (_dir, helper) = fake(body);
            let result = helper.look_up(&link()).await;

            assert_eq!(result, Err(reason));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn times_out_and_kills_a_stalled_lookup() {
        let (_dir, helper) = fake("exec sleep 60");
        let result = helper.look_up(&link()).await;

        assert_eq!(result, Err(Error::TimedOut));
    }

    #[tokio::test]
    async fn progress_lines_share_one_output_budget() {
        let line = b"{\"type\":\"progress\",\"bytes\":25,\"total\":50,\"speed\":5,\"step\":\"downloading\"}\n";
        let input = line.repeat(2);
        let mut seen = Vec::new();

        let result = read_events(input.as_slice(), line.len() as u64, |event| {
            seen.push(event.bytes);
            Ok(())
        })
        .await;

        assert_eq!(seen, [25]);
        assert_eq!(result, Err(Error::TooLarge));
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn dropping_a_lookup_kills_the_process() {
        let (dir, helper) = fake(
            r#"echo $$ > "$0.pid"
exec sleep 30"#,
        );
        let pid = dir.path().join("helper.pid");
        let task = tokio::spawn(async move { helper.look_up(&link()).await });

        let process = timeout(Duration::from_secs(3), async {
            loop {
                if let Ok(value) = fs::read_to_string(&pid)
                    && let Ok(id) = value.trim().parse::<u32>()
                {
                    break PathBuf::from(format!("/proc/{id}"));
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();

        assert!(process.is_dir());

        task.abort();

        assert!(task.await.unwrap_err().is_cancelled());

        timeout(FAREWELL + Duration::from_secs(3), async {
            while process.exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_dropped_helper_may_clean_up_first() {
        let (dir, helper) = fake(
            r#"echo $$ > "$0.pid"
read -r stop
echo tidy > "$0.done""#,
        );
        let begun = dir.path().join("helper.pid");
        let done = dir.path().join("helper.done");
        let task = tokio::spawn(async move { helper.look_up(&link()).await });
        let appears = |path: PathBuf| async move {
            timeout(Duration::from_secs(3), async {
                while !path.exists() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
        };

        appears(begun).await.unwrap();
        task.abort();
        appears(done).await.unwrap();
    }

    #[tokio::test]
    async fn missing_program() {
        let dir = tempfile::tempdir().unwrap();
        let helper = Helper::at(dir.path().join("missing"));

        assert_eq!(helper.look_up(&link()).await, Err(Error::HelperMissing));
    }
}
