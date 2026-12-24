use std::{collections::HashMap, ops::Range};

use akaru_app::{Country, MangaDirection, MangaMode};
use slint::Model;

use crate::MangaImage;

const TWO_PAGES: f32 = 1.3;
const TALL_PAGE: f32 = 0.45;
const WIDE_PAGE: f32 = 1.0;
const JUDGED_PAGES: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Layout {
    #[default]
    Strip,
    Single,
    Double,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Surroundings {
    pub origin: Option<Country>,
    pub tracked: bool,
    pub tall_pages: bool,
    pub fits_two: bool,
}

impl Surroundings {
    fn webtoon(self) -> bool {
        self.tall_pages
            || matches!(
                self.origin,
                Some(Country::SouthKorea | Country::China | Country::Taiwan)
            )
    }

    pub(super) fn layout(self, mode: MangaMode) -> Layout {
        match mode {
            MangaMode::Strip => Layout::Strip,
            MangaMode::Single => Layout::Single,
            MangaMode::Double => Layout::Double,
            MangaMode::Auto if self.webtoon() => Layout::Strip,
            MangaMode::Auto if self.fits_two => Layout::Double,
            MangaMode::Auto => Layout::Single,
        }
    }

    pub(super) fn right_to_left(self, direction: MangaDirection) -> bool {
        match direction {
            MangaDirection::LeftToRight => false,
            MangaDirection::RightToLeft => true,
            MangaDirection::Auto => match self.origin {
                Some(origin) => origin == Country::Japan,
                None => self.tracked,
            },
        }
    }
}

pub(super) fn fits_two(width: f32, height: f32) -> bool {
    width >= height * TWO_PAGES
}

pub(super) fn tall_pages(ratios: &HashMap<usize, f32>, total: usize) -> Option<bool> {
    let known = ratios.len();
    let needed = total.min(JUDGED_PAGES);
    let tall = ratios.values().filter(|ratio| **ratio < TALL_PAGE).count();

    if known > needed {
        None
    } else if tall * 2 > known {
        Some(true)
    } else {
        (known == needed).then_some(false)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Paging<'a> {
    pub layout: Layout,
    pub first_alone: bool,
    pub total: usize,
    pub ratios: &'a HashMap<usize, f32>,
}

impl Paging<'_> {
    fn wide(&self, page: usize) -> bool {
        self.ratios
            .get(&page)
            .is_some_and(|ratio| *ratio > WIDE_PAGE)
    }

    fn alone(&self, page: usize) -> bool {
        self.wide(page) || (self.first_alone && page == 0)
    }

    pub(super) fn start(&self, page: usize) -> usize {
        if self.layout != Layout::Double || self.alone(page) {
            return page;
        }

        let base = (0..page)
            .rev()
            .find(|earlier| self.alone(*earlier))
            .map_or(0, |earlier| earlier + 1);

        base + (page - base) / 2 * 2
    }

    pub(super) fn end(&self, start: usize) -> usize {
        let pair = self.layout == Layout::Double && !self.alone(start) && !self.wide(start + 1);

        self.total.min(start + if pair { 2 } else { 1 })
    }

    pub(super) fn visible(&self, start: usize) -> Range<usize> {
        if self.layout == Layout::Strip {
            0..self.total
        } else {
            start..self.end(start)
        }
    }

    pub(super) fn label(&self, start: usize) -> String {
        if self.total == 0 {
            return String::new();
        }

        let last = self.end(start).max(start + 1);

        if last > start + 1 {
            format!("{}–{last}", start + 1)
        } else {
            (start + 1).to_string()
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct StripView {
    pub top: f32,
    pub width: f32,
    pub gap: f32,
    pub height: f32,
    pub at_end: bool,
}

pub(super) fn strip_page(pages: &impl Model<Data = MangaImage>, view: StripView) -> Option<usize> {
    let mut high = pages.row_count().checked_sub(1)?;

    if view.at_end {
        return Some(high);
    }

    let mut low = 0;

    while low < high {
        let mid = low + (high - low).div_ceil(2);
        let row = pages.row_data(mid)?;
        let previous = pages.row_data(mid - 1)?;

        let inset =
            (row.strip_height.min(previous.strip_height) * view.width * 0.5).min(view.height * 0.2);
        let boundary = row.strip_offset * view.width + mid as f32 * view.gap - inset;

        if view.top >= boundary {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    Some(low)
}

pub(super) fn strip_step(
    pages: &impl Model<Data = MangaImage>,
    view: StripView,
    direction: i32,
) -> f32 {
    let sign = if direction < 0 { -1.0 } else { 1.0 };
    let reach = view.height * 0.4..=view.height * 0.95;

    pages
        .iter()
        .enumerate()
        .map(|(index, page)| {
            let edge = page.strip_offset * view.width + index as f32 * view.gap;

            (edge - view.top) * sign
        })
        .filter(|distance| reach.contains(distance))
        .fold(None, |furthest: Option<f32>, distance| {
            Some(furthest.map_or(distance, |furthest| furthest.max(distance)))
        })
        .unwrap_or(view.height * 0.9)
        * sign
}

pub(super) fn strip_adjustment(index: usize, current: usize, old: f32, new: f32) -> f32 {
    if index < current {
        new.clamp(0.05, 8.0).recip() - old.clamp(0.05, 8.0).recip()
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use akaru_app::{Country, MangaDirection, MangaMode};
    use slint::VecModel;

    use super::{
        Layout, Paging, StripView, Surroundings, fits_two, strip_adjustment, strip_page,
        strip_step, tall_pages,
    };
    use crate::MangaImage;

    fn paging(layout: Layout, total: usize, ratios: &HashMap<usize, f32>) -> Paging<'_> {
        Paging {
            layout,
            first_alone: false,
            total,
            ratios,
        }
    }

    fn spreads(paging: Paging<'_>) -> Vec<Vec<usize>> {
        let mut start = 0;
        let mut spreads = Vec::new();

        while start < paging.total {
            assert_eq!(paging.start(start), start);

            let spread = paging.visible(start);

            start = spread.end;
            spreads.push(spread.collect());
        }

        spreads
    }

    fn strip(heights: &[f32]) -> VecModel<MangaImage> {
        let mut offset = 0.0;

        VecModel::from(
            heights
                .iter()
                .map(|height| {
                    let page = MangaImage {
                        strip_offset: offset,
                        strip_height: *height,
                        ..Default::default()
                    };

                    offset += height;
                    page
                })
                .collect::<Vec<_>>(),
        )
    }

    fn view(top: f32) -> StripView {
        StripView {
            top,
            width: 100.0,
            gap: 0.0,
            height: 514.0,
            at_end: false,
        }
    }

    #[test]
    fn two_pages_stand_side_by_side_when_the_window_is_wide_enough() {
        let window = |width, height| {
            Surroundings {
                fits_two: fits_two(width, height),
                ..Default::default()
            }
            .layout(MangaMode::Auto)
        };

        for (width, height) in [
            (2560.0, 1440.0),
            (1920.0, 1080.0),
            (1280.0, 800.0),
            (1024.0, 768.0),
        ] {
            assert_eq!(window(width, height), Layout::Double);
        }

        for (width, height) in [(1280.0, 1440.0), (1080.0, 1920.0), (800.0, 800.0)] {
            assert_eq!(window(width, height), Layout::Single);
        }
    }

    #[test]
    fn a_webtoon_stays_one_strip_and_a_chosen_mode_always_wins() {
        let manga = Surroundings {
            origin: Some(Country::Japan),
            fits_two: true,
            ..Default::default()
        };
        let manhwa = Surroundings {
            origin: Some(Country::SouthKorea),
            ..manga
        };
        let tall = Surroundings {
            tall_pages: true,
            ..manga
        };

        assert_eq!(manga.layout(MangaMode::Auto), Layout::Double);
        assert_eq!(manhwa.layout(MangaMode::Auto), Layout::Strip);
        assert_eq!(tall.layout(MangaMode::Auto), Layout::Strip);
        assert_eq!(manhwa.layout(MangaMode::Double), Layout::Double);
        assert_eq!(manga.layout(MangaMode::Strip), Layout::Strip);
        assert_eq!(manga.layout(MangaMode::Single), Layout::Single);
    }

    #[test]
    fn japanese_titles_read_from_right_to_left() {
        let from = |origin, tracked| {
            Surroundings {
                origin,
                tracked,
                ..Default::default()
            }
            .right_to_left(MangaDirection::Auto)
        };

        assert!(from(Some(Country::Japan), true));
        assert!(!from(Some(Country::SouthKorea), true));
        assert!(from(None, true));
        assert!(!from(None, false));
        assert!(Surroundings::default().right_to_left(MangaDirection::RightToLeft));
        assert!(
            !Surroundings {
                origin: Some(Country::Japan),
                ..Default::default()
            }
            .right_to_left(MangaDirection::LeftToRight)
        );
    }

    #[test]
    fn the_first_pages_tell_a_strip_from_a_book() {
        let known = |ratios: &[f32]| ratios.iter().copied().enumerate().collect();

        assert_eq!(tall_pages(&known(&[0.2]), 40), Some(true));
        assert_eq!(tall_pages(&known(&[0.7]), 40), None);
        assert_eq!(tall_pages(&known(&[0.2, 0.7]), 40), None);
        assert_eq!(tall_pages(&known(&[0.7, 0.2, 0.2]), 40), Some(true));
        assert_eq!(tall_pages(&known(&[0.7, 0.2, 0.7]), 40), Some(false));
        assert_eq!(tall_pages(&known(&[0.2]), 1), Some(true));
        assert_eq!(tall_pages(&known(&[0.2; 4]), 40), None);
    }

    #[test]
    fn a_wide_page_stands_alone_and_the_pairs_start_again_after_it() {
        let none = HashMap::new();
        let wide = HashMap::from([(3, 1.4), (4, 0.7)]);

        assert_eq!(
            spreads(paging(Layout::Double, 5, &none)),
            [vec![0, 1], vec![2, 3], vec![4]]
        );
        assert_eq!(
            spreads(paging(Layout::Double, 8, &wide)),
            [vec![0, 1], vec![2], vec![3], vec![4, 5], vec![6, 7]]
        );
        assert_eq!(
            spreads(Paging {
                first_alone: true,
                ..paging(Layout::Double, 6, &none)
            }),
            [vec![0], vec![1, 2], vec![3, 4], vec![5]]
        );
        assert_eq!(
            spreads(paging(Layout::Single, 2, &wide)),
            [vec![0], vec![1]]
        );
    }

    #[test]
    fn only_the_visible_pages_are_shown_even_in_long_chapters() {
        let none = HashMap::new();
        let double = paging(Layout::Double, 10_000, &none);

        assert_eq!(double.start(51), 50);
        assert_eq!(double.visible(50), 50..52);
        assert_eq!(paging(Layout::Single, 10_000, &none).visible(50), 50..51);
        assert_eq!(paging(Layout::Strip, 10_000, &none).visible(50), 0..10_000);
        assert_eq!(paging(Layout::Double, 0, &none).visible(0), 0..0);
    }

    #[test]
    fn page_badges_name_both_pages_of_a_spread() {
        let none = HashMap::new();

        assert_eq!(paging(Layout::Double, 30, &none).label(2), "3–4");
        assert_eq!(paging(Layout::Double, 29, &none).label(28), "29");
        assert_eq!(paging(Layout::Strip, 30, &none).label(4), "5");
        assert_eq!(paging(Layout::Strip, 0, &none).label(0), "");
    }

    #[test]
    fn mixed_height_strip_has_one_reversible_boundary_per_page() {
        let pages = strip(&[7.0, 0.8, 7.0]);
        let at = |top| strip_page(&pages, view(top)).unwrap();

        assert_eq!(
            [659., 660., 700., 739., 740., 700., 659.].map(at),
            [0, 1, 1, 1, 2, 1, 0]
        );
        assert_eq!(
            strip_page(
                &pages,
                StripView {
                    gap: 10.0,
                    ..view(750.0)
                }
            ),
            Some(1)
        );
        assert_eq!(
            strip_page(
                &pages,
                StripView {
                    width: 200.0,
                    ..view(1400.0)
                }
            ),
            Some(1)
        );
        assert_eq!(
            strip_page(
                &pages,
                StripView {
                    at_end: true,
                    ..view(600.0)
                }
            ),
            Some(2)
        );
    }

    #[test]
    fn a_step_through_a_strip_stops_at_pages_and_never_skips_a_part_of_a_tall_one() {
        let book = strip(&[4.0, 4.0, 4.0]);
        let webtoon = strip(&[30.0, 30.0]);

        assert_eq!(strip_step(&book, view(0.0), 1), 400.0);
        assert_eq!(strip_step(&book, view(400.0), 1), 400.0);
        assert_eq!(strip_step(&book, view(400.0), -1), -400.0);
        assert!((strip_step(&webtoon, view(0.0), 1) - 462.6).abs() < 0.01);
        assert_eq!(strip_step(&webtoon, view(2700.0), 1), 300.0);
        assert!((strip_step(&webtoon, view(3000.0), -1) + 462.6).abs() < 0.01);
    }

    #[test]
    fn loaded_images_before_the_anchor_shift_it_by_their_height_difference() {
        assert_eq!(strip_adjustment(1, 2, 1.0, 0.5), 1.0);
        assert_eq!(strip_adjustment(1, 2, 0.5, 1.0), -1.0);
        assert_eq!(strip_adjustment(2, 2, 1.0, 0.5), 0.0);
        assert_eq!(strip_adjustment(3, 2, 1.0, 0.5), 0.0);
    }
}
