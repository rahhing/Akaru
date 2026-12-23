use std::rc::Rc;

use akaru_app::{
    App,
    extensions::{ExtensionSnapshot, MarketplaceExtension},
    streaming::{StreamingSettings, StreamingSource},
};

use super::{
    DEBRID_ACCOUNTS, SettingsHub, button, choice, row,
    table::{Described, named_width},
};
use crate::{AppWindow, SettingRow, navigation::ExtensionShelf};

const ACCOUNT: &str = "debrid api key token login cached direct";
const NAMED: usize = 3;
const ANY: &str = "Any";

struct Offer {
    shelf: ExtensionShelf,
    id: &'static str,
    label: &'static str,
    words: &'static str,
}

const OFFERS: [Offer; 5] = [
    Offer {
        shelf: ExtensionShelf::Torrents,
        id: "sources.torrents",
        label: "Torrent trackers",
        words: "torrent tracker indexer nyaa provider source release",
    },
    Offer {
        shelf: ExtensionShelf::Online,
        id: "sources.online",
        label: "Online streaming",
        words: "stream site website provider source",
    },
    Offer {
        shelf: ExtensionShelf::Manga,
        id: "sources.manga",
        label: "Manga",
        words: "chapter comic scanlation provider source",
    },
    Offer {
        shelf: ExtensionShelf::Novels,
        id: "sources.novels",
        label: "Novels",
        words: "light novel web novel chapter provider source",
    },
    Offer {
        shelf: ExtensionShelf::Catalogs,
        id: "sources.catalogs",
        label: "Catalogs",
        words: "movies shows lists addon source",
    },
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Provider {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Sources {
    pub installed: [Vec<String>; 5],
    pub offered: [usize; 5],
    pub torrents: Vec<Provider>,
    pub online: Vec<Provider>,
}

impl Sources {
    pub(super) fn read(app: &App) -> Self {
        let snapshot = app.extensions().and_then(|profile| profile.snapshot()).ok();
        let (installed, offered) = snapshot
            .map(|snapshot| stock(&snapshot))
            .unwrap_or_default();

        Self {
            installed,
            offered,
            torrents: providers(app, StreamingSource::Torrent),
            online: providers(app, StreamingSource::Online),
        }
    }

    fn providers(&self, source: StreamingSource) -> &[Provider] {
        match source {
            StreamingSource::Online => &self.online,
            _ => &self.torrents,
        }
    }
}

fn stock(snapshot: &ExtensionSnapshot) -> ([Vec<String>; 5], [usize; 5]) {
    let on = |entry: &MarketplaceExtension, shelf: ExtensionShelf| entry.kind == shelf.kind();

    let installed = ExtensionShelf::ALL.map(|shelf| {
        snapshot
            .installed
            .iter()
            .filter(|item| item.enabled && on(&item.entry, shelf))
            .map(|item| item.entry.name.clone())
            .collect()
    });
    let offered = ExtensionShelf::ALL.map(|shelf| {
        snapshot
            .marketplace
            .iter()
            .filter(|entry| !entry.broken && !entry.deprecated && on(entry, shelf))
            .count()
    });

    (installed, offered)
}

fn providers(app: &App, source: StreamingSource) -> Vec<Provider> {
    let providers = app.streaming_providers(source).unwrap_or_default();

    providers
        .iter()
        .map(|provider| {
            let shared = providers
                .iter()
                .filter(|other| other.name == provider.name)
                .count()
                > 1;

            Provider {
                id: provider.id.clone(),
                name: if shared {
                    format!("{} · {}", provider.name, provider.id)
                } else {
                    provider.name.clone()
                },
            }
        })
        .collect()
}

fn holdings(installed: &[String], offered: usize) -> String {
    let named = installed
        .iter()
        .take(NAMED)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");

    match (installed.len(), offered) {
        (0, 0) => "None installed.".to_owned(),
        (0, 1) => "None installed. The marketplace has 1.".to_owned(),
        (0, offered) => format!("None installed. The marketplace has {offered}."),
        (count, _) if count > NAMED => format!("{named} and {} more", count - NAMED),
        _ => named,
    }
}

pub(super) fn shelf(id: &str) -> Option<ExtensionShelf> {
    OFFERS
        .iter()
        .find(|offer| offer.id == id)
        .map(|offer| offer.shelf)
}

fn preferred(id: &str, label: &str, chosen: &str, providers: &[Provider]) -> Option<SettingRow> {
    if providers.len() < 2 {
        return None;
    }

    let value = providers
        .iter()
        .find(|provider| provider.id == chosen)
        .map_or(ANY, |provider| provider.name.as_str());
    let options: Vec<_> = std::iter::once(ANY)
        .chain(providers.iter().map(|provider| provider.name.as_str()))
        .map(str::to_owned)
        .collect();
    let width = named_width(options.len());

    Some(choice(id, "", label, "", value.to_owned(), options).width(width))
}

fn debrid_rows(settings: &StreamingSettings, keys: Option<[bool; 4]>) -> Vec<SettingRow> {
    let accounts = DEBRID_ACCOUNTS
        .into_iter()
        .zip(keys.unwrap_or_default())
        .filter_map(|(account, connected)| connected.then_some(account))
        .collect::<Vec<_>>();
    let mut rows = Vec::new();

    if accounts.len() > 1 {
        let active = accounts
            .iter()
            .find(|(account, _)| settings.debrid == Some(*account))
            .map_or("", |(_, label)| *label);
        let options = accounts
            .iter()
            .map(|(_, label)| (*label).to_owned())
            .collect();

        rows.push(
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

    rows.extend(
        DEBRID_ACCOUNTS
            .into_iter()
            .enumerate()
            .map(|(index, (account, label))| {
                let id = format!("streaming.account:{index}");
                let Some(keys) = keys else {
                    return row(&id, "", label, "Checking account…").words(ACCOUNT);
                };
                let connected = keys[index];
                let detail = match (connected, settings.debrid == Some(account)) {
                    (true, true) => "Active account",
                    (true, false) => "Connected",
                    _ => "",
                };

                button(
                    &id,
                    "",
                    label,
                    detail,
                    if connected { "Disconnect" } else { "Connect" },
                )
                .words(ACCOUNT)
            }),
    );
    if let Some(first) = rows.first_mut() {
        first.section = "Debrid".into();
    }
    rows
}

pub(crate) fn source_rows(
    sources: &Sources,
    settings: &StreamingSettings,
    keys: Option<[bool; 4]>,
) -> Vec<SettingRow> {
    let mut rows = debrid_rows(settings, keys);
    let mut offers = Vec::new();

    for (index, offer) in OFFERS.iter().enumerate() {
        let installed = &sources.installed[index];
        let offered = sources.offered[index];

        if installed.is_empty() && offered == 0 {
            continue;
        }

        offers.push(
            button(
                offer.id,
                "",
                offer.label,
                &holdings(installed, offered),
                "Browse",
            )
            .words(offer.words),
        );

        offers.extend(match offer.shelf {
            ExtensionShelf::Torrents => preferred(
                "streaming.torrent-provider",
                "Preferred torrent tracker",
                &settings.torrent_provider,
                &sources.torrents,
            )
            .map(|row| row.words("source torrent provider")),
            ExtensionShelf::Online => preferred(
                "streaming.online-provider",
                "Preferred streaming site",
                &settings.online_provider,
                &sources.online,
            )
            .map(|row| row.words("source online provider")),
            _ => None,
        });
    }

    offers.push(
        button(
            "streaming.extensions",
            "",
            "Installed extensions",
            "Update, turn off or remove the ones you have.",
            "Manage",
        )
        .words("plugins addons add-ons marketplace sources providers"),
    );
    if let Some(first) = offers.first_mut() {
        first.section = "Trackers and other sources".into();
    }

    rows.extend(offers);
    rows
}

impl SettingsHub {
    pub(super) fn refresh_sources(&self) {
        let sources = Sources::read(&self.ctx.app);

        self.state.borrow_mut().sources = sources;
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

    pub(super) fn choose_provider(
        self: &Rc<Self>,
        ui: &AppWindow,
        source: StreamingSource,
        value: &str,
    ) {
        let provider = self
            .state
            .borrow()
            .sources
            .providers(source)
            .iter()
            .find(|provider| provider.name == value)
            .map(|provider| provider.id.clone())
            .unwrap_or_default();

        self.update(ui, move |settings| match source {
            StreamingSource::Online => settings.streaming.online_provider.clone_from(&provider),
            _ => settings.streaming.torrent_provider.clone_from(&provider),
        });
    }
}

#[cfg(test)]
mod tests {
    use slint::Model;

    use super::*;

    fn provider(name: &str) -> Provider {
        Provider {
            id: name.to_lowercase(),
            name: name.to_owned(),
        }
    }

    fn find<'a>(rows: &'a [SettingRow], id: &str) -> Option<&'a SettingRow> {
        rows.iter().find(|row| row.id == id)
    }

    #[test]
    fn a_shelf_says_what_is_installed_and_what_can_be_added() {
        let names = ["Nyaa", "AnimeTosho", "SubsPlease", "Tokyo Toshokan"].map(str::to_owned);

        assert_eq!(holdings(&[], 24), "None installed. The marketplace has 24.");
        assert_eq!(holdings(&names[..2], 24), "Nyaa, AnimeTosho");
        assert_eq!(
            holdings(&names, 24),
            "Nyaa, AnimeTosho, SubsPlease and 1 more"
        );
    }

    #[test]
    fn debrid_comes_first_and_every_source_leads_to_its_shelf() {
        let sources = Sources {
            offered: [24, 42, 54, 0, 13],
            ..Default::default()
        };

        let rows = source_rows(&sources, &Default::default(), Some([false; 4]));

        assert_eq!(rows[0].section, "Debrid");
        assert_eq!(rows[0].label, "TorBox");
        assert_eq!(rows[0].action, "Connect");
        assert!(find(&rows, "streaming.active-debrid").is_none());
        assert!(find(&rows, "sources.novels").is_none());

        for id in ["sources.torrents", "sources.online", "sources.manga"] {
            assert_eq!(find(&rows, id).unwrap().action, "Browse");
            assert!(shelf(id).is_some());
        }
    }

    #[test]
    fn a_favourite_is_only_asked_for_when_there_is_a_choice() {
        let one = Sources {
            offered: [24, 42, 0, 0, 0],
            torrents: vec![provider("Nyaa")],
            ..Default::default()
        };
        let two = Sources {
            torrents: vec![provider("Nyaa"), provider("AnimeTosho")],
            ..one.clone()
        };
        let settings = StreamingSettings {
            torrent_provider: "animetosho".into(),
            ..Default::default()
        };

        let without = source_rows(&one, &settings, None);
        let with = source_rows(&two, &settings, None);
        let choice = find(&with, "streaming.torrent-provider").unwrap();

        assert!(find(&without, "streaming.torrent-provider").is_none());
        assert_eq!(choice.value, "AnimeTosho");
        assert_eq!(choice.options.row_count(), 3);
    }
}
