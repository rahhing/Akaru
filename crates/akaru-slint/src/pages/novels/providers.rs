use std::{collections::BTreeMap, sync::Arc};

use akaru_app::{NovelKind, NovelSearchResult, ReadingError, ReadingProfile};

use super::{
    Cached, Card, ImageSource, NovelRequest, NovelsController, Progress, Shelf, catalogue,
};
use crate::{NovelsData, pages::notice, text};

pub(super) const HISTORY: usize = 2;
pub(super) const FIRST_SOURCE: usize = HISTORY + 1;

type Library = BTreeMap<(String, String), Cached>;

impl Card {
    fn edition(
        provider: &str,
        item: NovelSearchResult,
        kind: NovelKind,
        cached: Option<&Cached>,
        profile: &ReadingProfile,
    ) -> Arc<Self> {
        let mut detail = match kind {
            NovelKind::WebNovel => "Web novel",
            NovelKind::LightNovel => "Light novel",
        }
        .to_owned();
        let mut progress = Progress {
            action: "Read".into(),
            ..Default::default()
        };
        let mut banner = item.banner.clone();

        if let Some(work) = cached {
            let (saved, caption) = work.progress(profile);

            if saved.started {
                detail = caption;
            }
            if banner.is_empty() {
                banner.clone_from(&work.item.banner);
            }
            progress = saved;
        }

        Arc::new(Self {
            progress,
            source: None,
            description: text::strip_markup(&item.synopsis),
            title: item.title.clone(),
            detail,
            cover: ImageSource::new(provider, &item.cover),
            banner: ImageSource::new(provider, &banner),
            page: NovelRequest::Provider {
                provider: provider.into(),
                item,
                view: Default::default(),
            }
            .page(),
        })
    }
}

impl NovelsController {
    pub(super) fn load_sources(
        &self,
        kind: NovelKind,
        query: String,
        aliases: Vec<String>,
        editions: bool,
        cached: Library,
    ) {
        let weak = self.me.clone();
        let app = self.ctx.app.clone();
        let profile = self.profile.clone();
        let generation = self.generation.get();
        let browsing = !editions && query.is_empty();
        let offline = self.ctx.app.is_offline_mode();
        let cached = Arc::new(cached);
        let history = cached.clone();

        self.pending.set(self.pending.get() + 1);
        self.preparing.set(self.preparing.get() + 1);
        self.ctx.spawn(
            async move {
                let providers = app.novel_sources(kind)?;
                let mut cards = Vec::new();

                if browsing {
                    for ((provider, _), work) in history.iter() {
                        if providers.iter().any(|source| source.id == *provider) {
                            let card = Card::edition(
                                provider,
                                work.item.clone(),
                                kind,
                                Some(work),
                                &profile,
                            );

                            if card.progress.started {
                                cards.push(card);
                            }
                        }
                    }
                }

                Ok::<_, ReadingError>((providers, cards))
            },
            move |result| {
                let Some(this) = weak
                    .upgrade()
                    .filter(|this| generation == this.generation.get())
                else {
                    return;
                };
                let Some(ui) = this.ctx.ui.upgrade() else {
                    return;
                };

                this.preparing.set(this.preparing.get() - 1);
                this.pending.set(this.pending.get() - 1);

                let (providers, cards) = match result {
                    Ok(found) => found,
                    Err(error) => {
                        notice::report("Novel sources", &error);
                        this.failed.set(true);
                        this.render(&ui);
                        return;
                    }
                };

                if browsing {
                    this.sources.borrow_mut().insert(
                        HISTORY,
                        vec![Shelf {
                            title: String::new(),
                            cards,
                        }],
                    );
                }
                if offline || this.genre.get() > 0 {
                    this.render(&ui);
                    return;
                }

                for (index, provider) in providers.into_iter().enumerate() {
                    let app = this.ctx.app.clone();
                    let profile = this.profile.clone();
                    let search = query.clone();
                    let names = std::iter::once(search.clone())
                        .chain(aliases.iter().cloned())
                        .collect::<Vec<_>>();
                    let history = cached.clone();
                    let slot = index + FIRST_SOURCE;

                    if browsing {
                        this.provider_slots
                            .borrow_mut()
                            .insert(slot, (provider.name.clone(), 1));
                    }
                    this.load(slot, async move {
                        let results = if search.is_empty() {
                            app.list_novels(&provider.id).await?
                        } else if editions && kind == NovelKind::WebNovel {
                            catalogue::editions(&app, &provider.id, &names).await?
                        } else {
                            app.search_novels(&provider.id, search).await?
                        };
                        let cards = results
                            .into_iter()
                            .map(|item| {
                                let cached = history.get(&(provider.id.clone(), item.id.clone()));

                                Card::edition(&provider.id, item, kind, cached, &profile)
                            })
                            .collect();

                        Ok(vec![Shelf {
                            title: provider.name,
                            cards,
                        }])
                    });
                }
                this.render(&ui);
            },
        );
    }

    pub(super) fn append_sources(
        &self,
        data: &NovelsData<'_>,
        shelves: &mut Vec<Shelf>,
        phases: &mut Vec<i32>,
    ) {
        let sources = self.sources.borrow();
        let slots = self.provider_slots.borrow();

        if !data.get_query().is_empty() {
            shelves.extend(
                sources
                    .range(FIRST_SOURCE..)
                    .flat_map(|(_, rows)| rows)
                    .cloned(),
            );
            phases.resize(shelves.len(), 0);
            return;
        }
        for (&slot, (title, phase)) in slots.iter() {
            if let Some(shelf) = sources.get(&slot).and_then(|rows| rows.first()) {
                shelves.push(shelf.clone());
            } else {
                shelves.push(Shelf {
                    title: title.clone(),
                    cards: Vec::new(),
                });
            }
            phases.push(*phase);
        }
    }
}
