use std::{collections::BTreeSet, sync::Arc};

use akaru_app::{App, NovelKind, NovelSearchResult, ReadingError, WebNovel};
use slint::ComponentHandle;

use super::{Card, ImageSource, NovelRequest, NovelsController, SIMILAR, Shelf};
use crate::{
    NovelsData, browser,
    pages::{notice, reading},
    text,
};

pub(super) fn normalized(name: &str) -> String {
    name.trim()
        .trim_end_matches(" (Novel)")
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub(super) async fn editions(
    app: &App,
    provider: &str,
    names: &[String],
) -> Result<Vec<NovelSearchResult>, ReadingError> {
    let targets = names
        .iter()
        .map(|name| normalized(name))
        .collect::<BTreeSet<_>>();
    let mut queried = BTreeSet::new();

    for name in names {
        let term = name.split(" (").next().unwrap_or(name).trim();

        if term.is_empty() || !queried.insert(normalized(term)) {
            continue;
        }

        let found = app.search_novels(provider, term.to_owned()).await?;
        let matches = found
            .into_iter()
            .filter(|book| {
                targets.contains(&normalized(&book.title))
                    || normalized(&book.title) == normalized(term)
            })
            .collect::<Vec<_>>();

        if !matches.is_empty() {
            return Ok(matches);
        }
    }
    Ok(Vec::new())
}

impl Card {
    pub(super) fn web(book: WebNovel) -> Self {
        let detail = [
            book.year,
            book.genres.first().cloned().unwrap_or_default(),
            if book.score.is_empty() {
                String::new()
            } else {
                format!("{} / 10", book.score)
            },
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");

        Self {
            title: book.title.clone(),
            cover: ImageSource::new("", &book.cover),
            banner: ImageSource::default(),
            page: NovelRequest::Catalogue {
                id: book.id,
                title: book.title,
                cover: book.cover,
            }
            .page(),
            description: book.description,
            progress: Default::default(),
            source: None,
            detail,
        }
    }
}

impl NovelsController {
    pub(super) fn open_catalogue(&self, id: u64, title: String, cover: String) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();
        let app = self.ctx.app.clone();
        let weak = self.me.clone();

        data.set_title(title.as_str().into());
        data.set_notice(notice::loading());
        self.set_images(ImageSource::new("", &cover), ImageSource::default());

        self.ctx.spawn(
            async move {
                let catalogue = app.novel_catalogue(NovelKind::WebNovel).await?;
                let book = catalogue.series(id).await?;

                Ok::<_, ReadingError>((catalogue, book))
            },
            move |result| {
                let Some(this) = weak.upgrade() else {
                    return;
                };
                let Some(ui) = this.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<NovelsData>();

                let (catalogue, book) = match result {
                    Ok(found) => found,
                    Err(error) => {
                        if this.ctx.offline.get() {
                            data.set_notice(notice::offline());
                        } else {
                            data.set_notice(notice::failure("Novel details", &error));
                        }
                        this.sync_focus(&ui);
                        return;
                    }
                };

                show_details(&data, &book);
                this.set_images(ImageSource::new("", &book.cover), ImageSource::default());
                this.browse_titles(1, book.title.clone(), book.aliases.clone());

                this.load(usize::MAX, async move {
                    let cards = catalogue
                        .similar(&book)
                        .await?
                        .into_iter()
                        .map(Card::web)
                        .map(Arc::new)
                        .collect();

                    Ok(vec![Shelf {
                        title: SIMILAR.into(),
                        cards,
                    }])
                });
            },
        );
    }

    pub(super) fn credit(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let url = ui.global::<NovelsData>().get_credit_url().to_string();

        if !url.starts_with("https://www.mangaupdates.com/series/") {
            return;
        }

        let weak = self.me.clone();

        self.ctx.spawn(
            async move { tokio::task::spawn_blocking(move || browser::open(&url)).await },
            move |result| {
                let Some(this) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(Ok(opened)) => {
                        if let Some(message) = opened.notice("MangaUpdates link") {
                            this.ctx.toast(&message);
                        }
                    }
                    _ => this.ctx.toast("Couldn’t open the link. Try again."),
                }
            },
        );
    }
}

pub(crate) fn show_details(data: &NovelsData<'_>, book: &WebNovel) {
    let score = if book.score.is_empty() {
        String::new()
    } else {
        format!(
            "{} · {}",
            book.score,
            text::count(book.votes as usize, "vote", "votes")
        )
    };

    data.set_title(book.title.as_str().into());
    data.set_score_text(score.into());
    data.set_facts(text::facts([
        book.year.clone(),
        book.authors.join(", "),
        book.status.clone(),
        book.genres.join(", "),
    ]));
    data.set_other_names(book.aliases.join(" · ").into());
    data.set_description(reading::story(&book.description));
    data.set_credit_url(book.url.as_str().into());
}
