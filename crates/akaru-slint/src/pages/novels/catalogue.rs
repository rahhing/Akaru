use std::{collections::BTreeSet, sync::Arc};

use akaru_app::{App, NovelSearchResult, ReadingError, WebNovel, WebNovels};
use slint::ComponentHandle;

use super::{Card, ImageSource, NovelRequest, NovelsController, SIMILAR, Shelf};
use crate::{
    NovelsData,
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

pub(super) fn names(title: &str, aliases: &[String]) -> BTreeSet<String> {
    std::iter::once(title)
        .chain(aliases.iter().map(String::as_str))
        .flat_map(|name| [name, name.split(" (").next().unwrap_or(name)])
        .map(normalized)
        .filter(|name| !name.is_empty())
        .collect()
}

pub(super) fn series(title: &str) -> String {
    let words = title.split_whitespace().collect::<Vec<_>>();
    let plain = |word: &str| {
        word.trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    };
    let number = |word: &str| {
        let word = plain(word);

        !word.is_empty() && word.chars().all(|c| c.is_ascii_digit() || c == '.')
    };

    let volume = |word: &str| {
        let word = plain(word);

        ["volume", "vol.", "vol", "v"]
            .iter()
            .any(|mark| word.strip_prefix(mark).is_some_and(number))
    };

    let kept = match words.as_slice() {
        [rest @ .., mark, count]
            if matches!(plain(mark).as_str(), "volume" | "vol" | "v") && number(count) =>
        {
            rest
        }
        [rest @ .., last] if volume(last) => rest,
        whole => whole,
    };

    normalized(&if kept.is_empty() { &words } else { kept }.join(" "))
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
            banner: ImageSource::new("", &book.banner),
            page: NovelRequest::Catalogue {
                id: book.id,
                title: book.title,
                cover: book.cover,
                banner: book.banner,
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
    pub(super) fn open_catalogue(&self, id: u32, title: &str, cover: &str, banner: &str) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<NovelsData>();
        let app = self.ctx.app.clone();
        let weak = self.me.clone();

        data.set_title(title.into());
        data.set_notice(notice::loading());
        self.set_images(ImageSource::new("", cover), ImageSource::new("", banner));

        self.ctx.spawn(
            async move {
                let novels = app.web_novels().await?;
                let book = novels.series(id).await?;

                Ok::<_, ReadingError>((novels, book))
            },
            move |result| {
                let Some(this) = weak.upgrade() else {
                    return;
                };
                let Some(ui) = this.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<NovelsData>();

                let (novels, book) = match result {
                    Ok(found) => found,
                    Err(error) => {
                        data.set_notice(reading::failure("Novel details", &error));
                        this.sync_focus(&ui);
                        return;
                    }
                };

                show_details(&data, &book);
                this.browse_titles(1, book.title.clone(), book.aliases.clone());
                this.picture_catalogue(&novels, &book);

                this.load(usize::MAX, async move {
                    let cards = novels
                        .similar(&book)
                        .await?
                        .into_iter()
                        .map(Card::web)
                        .map(Arc::new)
                        .collect();

                    Ok(vec![Shelf::ready(SIMILAR, cards)])
                });
            },
        );
    }

    fn picture_catalogue(&self, novels: &WebNovels, book: &WebNovel) {
        let cover = ImageSource::new("", &book.cover);
        let known = self.header.borrow().1.clone();

        if !book.banner.is_empty() || !known.url.is_empty() {
            let banner = ImageSource::new("", &book.banner);

            self.set_images(cover, if banner.url.is_empty() { known } else { banner });
            return;
        }

        let novels = novels.clone();
        let book = book.clone();
        let weak = self.me.clone();

        self.set_images(cover.clone(), ImageSource::default());
        self.ctx.spawn(
            async move { novels.wide_picture(&book).await },
            move |banner| {
                if let Some(this) = weak.upgrade()
                    && let Some(banner) = banner
                {
                    this.set_images(cover, ImageSource::new("", &banner));
                }
            },
        );
    }

    pub(super) fn credit(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let url = ui.global::<NovelsData>().get_credit_url().to_string();

        if !url.starts_with("https://mangabaka.org/") {
            return;
        }

        self.ctx.browse(url, "MangaBaka link");
    }
}

pub(crate) fn show_details(data: &NovelsData<'_>, book: &WebNovel) {
    let score = match (book.score.as_str(), book.votes) {
        ("", _) => String::new(),
        (score, 0) => score.to_owned(),
        (score, votes) => format!("{score} · {}", text::count(votes as usize, "vote", "votes")),
    };
    let chapters = book
        .chapters
        .map(|chapters| text::count(chapters as usize, "chapter", "chapters"));

    data.set_title(book.title.as_str().into());
    data.set_score_text(score.into());
    data.set_facts(text::facts([
        book.year.clone(),
        book.authors.join(", "),
        chapters.unwrap_or_default(),
        book.status.clone(),
        book.genres.join(", "),
    ]));
    data.set_other_names(book.aliases.join(" · ").into());
    data.set_description(book.description.as_str().into());
    data.set_credit_url(book.url.as_str().into());
}

#[cfg(test)]
mod tests {
    use super::{names, series};

    #[test]
    fn a_volume_belongs_to_its_series() {
        for title in [
            "The Quiet Spire",
            "The Quiet Spire (Novel)",
            "The Quiet Spire, Vol. 3",
            "The Quiet Spire Volume 12",
            "The quiet spire v02",
            "The Quiet Spire: vol.4",
        ] {
            assert_eq!(series(title), "thequietspire", "{title}");
        }

        assert_eq!(series("Wolf Hunter"), "wolfhunter");
        assert_eq!(series("Level 1"), "level1");
        assert_eq!(series("86"), "86");
        assert_eq!(series("Volume 1"), "volume1");
    }

    #[test]
    fn a_title_is_known_by_all_its_names() {
        let known = names(
            "Wolf (Web Novel)",
            &["狼".to_owned(), "  ".to_owned(), "The Wolf".to_owned()],
        );

        assert!(known.contains(&series("Wolf")));
        assert!(known.contains(&series("狼")));
        assert!(known.contains(&series("The Wolf, Vol. 2")));
        assert!(!known.contains(&series("Wolf Hunter")));
        assert!(!known.contains(""));
    }
}
