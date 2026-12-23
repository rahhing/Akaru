use std::rc::Rc;

use akaru_app::streaming::{StreamingSettings, StreamingSource, TorrentClient};

use super::{
    DEBRID_ACCOUNTS, STREAMING_GROUPS, SettingsHub, button, choice, disclosure, row,
    table::{Described, Setting, label, labels, named, rows},
};
use crate::{AppWindow, SettingRow};

const CLIENTS: [(&str, TorrentClient); 3] = [
    ("Built-in", TorrentClient::BuiltIn),
    ("qBittorrent", TorrentClient::QBittorrent),
    ("Transmission", TorrentClient::Transmission),
];

const ACCOUNT: &str = "debrid api key token login";

type Streaming = Setting<StreamingSettings>;

const ONLINE: &[Streaming] = &[Streaming::switch(
    "streaming.dub",
    "Prefer dubbed episodes",
    |streaming| streaming.dub,
    |streaming, on| streaming.dub = on,
)
.detail("Choose dubbed streams when starting a title.")
.words("language dubbing dub dubbed audio english")];

const TORRENTS: &[Streaming] = &[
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
        [ONLINE, TORRENTS].into_iter().any(|table| {
            self.change_profile(ui, table, id, value, |settings| &mut settings.streaming)
        })
    }

    pub(super) fn choose_debrid(&self, ui: &AppWindow, value: &str) {
        let connected = self.state.borrow().debrid_keys.unwrap_or_default();

        if let Some((_, (account, _))) = DEBRID_ACCOUNTS
            .into_iter()
            .enumerate()
            .find(|(index, (_, label))| *label == value && connected[*index])
        {
            self.update(ui, move |settings| {
                settings.streaming.debrid = Some(account)
            });
        }
    }

    pub(super) fn choose_provider(&self, ui: &AppWindow, source: StreamingSource, value: &str) {
        let provider = provider_choices(&self.ctx.app, source)
            .into_iter()
            .find(|(_, label)| label == value)
            .map(|(provider, _)| provider)
            .unwrap_or_default();

        self.update(ui, move |settings| match source {
            StreamingSource::Online => settings.streaming.online_provider.clone_from(&provider),
            _ => settings.streaming.torrent_provider.clone_from(&provider),
        });
    }
}

pub(super) fn client_label(client: TorrentClient) -> String {
    label(&CLIENTS, &client)
}

fn provider_choices(app: &akaru_app::App, source: StreamingSource) -> Vec<(String, String)> {
    let providers = app.streaming_providers(source).unwrap_or_default();

    providers
        .iter()
        .map(|provider| {
            let shared = providers
                .iter()
                .filter(|other| other.name == provider.name)
                .count()
                > 1;
            let label = if shared {
                format!("{} · {}", provider.name, provider.id)
            } else {
                provider.name.clone()
            };

            (provider.id.clone(), label)
        })
        .collect()
}

pub(super) fn named_width(options: usize) -> f32 {
    (162.0 * options as f32).min(480.0)
}

pub(crate) fn streaming_rows(
    app: &akaru_app::App,
    settings: &StreamingSettings,
    visible: [bool; 3],
    keys: Option<[bool; 4]>,
) -> Vec<SettingRow> {
    let provider = |source, selected: &str, id, label| {
        let providers = provider_choices(app, source);

        if providers.is_empty() {
            return button(id, "", label, "Install a provider first.", "Install");
        }

        let any = "Any provider".to_owned();
        let value = providers
            .iter()
            .find(|(provider, _)| provider == selected)
            .map_or_else(|| any.clone(), |(_, label)| label.clone());
        let options: Vec<_> = std::iter::once(any)
            .chain(providers.into_iter().map(|(_, label)| label))
            .collect();
        let width = named_width(options.len());

        choice(id, "", label, "", value, options).width(width)
    };
    let expand = |index: usize| {
        let (key, name) = STREAMING_GROUPS[index];
        disclosure(key, name, visible[index])
    };
    let mut streaming = vec![expand(0)];

    if visible[0] {
        streaming.push(
            provider(
                StreamingSource::Online,
                &settings.online_provider,
                "streaming.online-provider",
                "Preferred online provider",
            )
            .words("source"),
        );
        streaming.extend(rows(ONLINE, settings));
    }
    streaming.push(expand(1));
    if visible[1] {
        streaming.push(
            provider(
                StreamingSource::Torrent,
                &settings.torrent_provider,
                "streaming.torrent-provider",
                "Preferred torrent provider",
            )
            .words("source torrent"),
        );
        streaming.extend(rows(TORRENTS, settings));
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
    }

    streaming.push(expand(2));
    if visible[2] {
        let accounts = DEBRID_ACCOUNTS
            .into_iter()
            .zip(keys.unwrap_or_default())
            .filter_map(|(account, connected)| connected.then_some(account))
            .collect::<Vec<_>>();
        let choose_account = accounts.len() > 1;

        if choose_account {
            let active = accounts
                .iter()
                .find(|(account, _)| settings.debrid == Some(*account))
                .map_or("", |(_, label)| *label);
            let options = accounts
                .into_iter()
                .map(|(_, label)| label.to_owned())
                .collect();

            streaming.push(
                choice(
                    "streaming.active-debrid",
                    "",
                    "Active account",
                    "",
                    active.to_owned(),
                    options,
                )
                .width(472.0)
                .words("debrid"),
            );
        }

        streaming.extend(DEBRID_ACCOUNTS.into_iter().enumerate().map(
            |(index, (account, label))| {
                let Some(keys) = keys else {
                    return row(
                        &format!("streaming.account:{index}"),
                        "",
                        label,
                        "Checking account…",
                    )
                    .words(ACCOUNT);
                };
                let connected = keys[index];
                let detail = if settings.debrid == Some(account) && connected {
                    "Active account"
                } else if connected {
                    "Connected"
                } else {
                    ""
                };

                button(
                    &format!("streaming.account:{index}"),
                    "",
                    label,
                    detail,
                    if connected { "Disconnect" } else { "Connect" },
                )
                .words(ACCOUNT)
            },
        ));
    }

    streaming.push(
        button(
            "streaming.extensions",
            "Providers",
            "Provider extensions",
            "Install torrent or online streaming providers.",
            "Open Extensions",
        )
        .words("plugins addons add-ons marketplace sources"),
    );
    streaming
}
