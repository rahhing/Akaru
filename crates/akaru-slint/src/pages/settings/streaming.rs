use std::rc::Rc;

use akaru_app::streaming::{StreamingSettings, TorrentClient};

use super::{
    SettingsHub, button,
    table::{Described, Setting, label, labels, named, rows},
};
use crate::{AppWindow, SettingRow};

const CLIENTS: [(&str, TorrentClient); 3] = [
    ("Built-in", TorrentClient::BuiltIn),
    ("qBittorrent", TorrentClient::QBittorrent),
    ("Transmission", TorrentClient::Transmission),
];

type Streaming = Setting<StreamingSettings>;

const STREAMING: &[Streaming] = &[
    Streaming::switch(
        "streaming.dub",
        "Prefer dubbed episodes",
        |streaming| streaming.dub,
        |streaming, on| streaming.dub = on,
    )
    .section("Streaming")
    .detail("Choose dubbed streams when starting a title.")
    .words("language dubbing dub dubbed audio english"),
    Streaming::choice(
        "streaming.resolution",
        "Preferred resolution",
        |streaming| match streaming.torrent_resolution.as_str() {
            "" => "Any".to_owned(),
            resolution => resolution.to_owned(),
        },
        |_| {
            ["Any", "720p", "1080p", "2160p"]
                .map(str::to_owned)
                .to_vec()
        },
        |streaming, value| {
            streaming.torrent_resolution = match value {
                "Any" => String::new(),
                resolution => resolution.to_owned(),
            };
            true
        },
    )
    .detail("Try matching releases first.")
    .words("video picture quality resolution 4k uhd hd full hd 720p 1080p"),
    Streaming::switch(
        "streaming.auto",
        "Choose releases automatically",
        |streaming| !streaming.manual_torrent_selection,
        |streaming, on| streaming.manual_torrent_selection = !on,
    )
    .detail("Play the best match for each episode.")
    .words("torrent automatic manual pick"),
    Streaming::choice(
        "streaming.client",
        "Download app",
        |streaming| label(&CLIENTS, &streaming.torrent_client),
        |_| labels(&CLIENTS),
        |streaming, value| {
            streaming.torrent_client = named(&CLIENTS, value).unwrap_or_default();
            true
        },
    )
    .detail("Used when you download a torrent to keep.")
    .width(348.0)
    .words("torrent client qbittorrent transmission"),
];

impl SettingsHub {
    pub(super) fn change_streaming(self: &Rc<Self>, ui: &AppWindow, id: &str, value: &str) -> bool {
        self.change_profile(ui, STREAMING, id, value, |settings| &mut settings.streaming)
    }
}

pub(super) fn client_label(client: TorrentClient) -> String {
    label(&CLIENTS, &client)
}

pub(crate) fn streaming_rows(settings: &StreamingSettings) -> Vec<SettingRow> {
    let mut streaming = rows(STREAMING, settings);

    if settings.torrent_client != TorrentClient::BuiltIn {
        streaming.push(
            button(
                "streaming.edit-client",
                "",
                &client_label(settings.torrent_client),
                "Set the address, username and password.",
                "Configure",
            )
            .words("torrent client password login"),
        );
    }
    streaming
}
