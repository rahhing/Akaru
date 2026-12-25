use std::{env, io::Write, os::fd::AsRawFd, process, time::Duration};

use slint::winit_030::winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};
use uuid::Uuid;
use zbus::connection::Builder;

use super::compact::{MARGIN_BOTTOM, MARGIN_RIGHT, MAX_WIDTH};

const KWIN: &str = "org.kde.KWin";
const SCRIPTING: &str = "org.kde.kwin.Scripting";
const LIMIT: Duration = Duration::from_millis(400);

pub(super) fn available(window: &Window) -> bool {
    matches!(
        window.window_handle().map(|handle| handle.as_raw()),
        Ok(RawWindowHandle::Wayland(_))
    ) && env::var_os("FLATPAK_ID").is_none()
        && env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| {
            desktop
                .split(':')
                .any(|name| name.eq_ignore_ascii_case("KDE"))
        })
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("could not write the temporary KWin script")]
    Script(#[from] std::io::Error),
    #[error("KWin scripting is unavailable")]
    Bus(#[from] zbus::Error),
    #[error("KWin declined to load the script")]
    Declined,
}

pub(super) async fn prepare() {
    if let Err(error) = install().await {
        tracing::debug!(%error, "using a normal picture in picture window");
    }
}

async fn install() -> Result<(), Error> {
    let bus = Builder::session().method_timeout(LIMIT).build().await?;
    let name = format!("akaru-pip-{}", Uuid::new_v4());
    let pid = process::id();
    let mut file = tempfile::tempfile()?;

    let path = format!("/proc/{pid}/fd/{}", file.as_raw_fd());
    let source = include_str!("kwin.js")
        .replace("PROCESS_ID", &pid.to_string())
        .replace("SCRIPT_ID", &name)
        .replace("MAX_WIDTH", &MAX_WIDTH.to_string())
        .replace("MARGIN_RIGHT", &MARGIN_RIGHT.to_string())
        .replace("MARGIN_BOTTOM", &MARGIN_BOTTOM.to_string());

    file.write_all(source.as_bytes())?;

    let reply = bus
        .call_method(
            Some(KWIN),
            "/Scripting",
            Some(SCRIPTING),
            "loadScript",
            &(path, &name),
        )
        .await?;
    let id: i32 = reply.body().deserialize()?;

    if id < 0 {
        return Err(Error::Declined);
    }

    let path = format!("/Scripting/Script{id}");

    if let Err(error) = bus
        .call_method(
            Some(KWIN),
            path.as_str(),
            Some("org.kde.kwin.Script"),
            "run",
            &(),
        )
        .await
    {
        let _ = bus
            .call_method(
                Some(KWIN),
                "/Scripting",
                Some(SCRIPTING),
                "unloadScript",
                &name,
            )
            .await;

        return Err(error.into());
    }
    Ok(())
}
