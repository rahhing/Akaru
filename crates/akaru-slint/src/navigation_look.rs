use akaru_focus::Direction;
use slint::{ComponentHandle, Model, ModelRc};

use crate::{AppWindow, Ids, NavItem, Navigation, NavigationEdge, ShellLayout, styles};

pub struct Look {
    pub edge: NavigationEdge,
    pub stops: fn(&Links) -> Vec<i32>,
    pub menu: fn(&Links) -> Vec<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Links {
    pub places: Vec<i32>,
    pub others: Vec<i32>,
    pub tools: Vec<i32>,
    pub tall_bar: Vec<i32>,
    pub more: i32,
    pub profile: i32,
}

pub const BAR: Look = Look {
    edge: NavigationEdge::Top,
    stops: bar_stops,
    menu: others,
};

pub const TOP_LINE: Look = Look {
    edge: NavigationEdge::Top,
    stops: in_line,
    menu: others,
};

pub const THUMB: Look = Look {
    edge: NavigationEdge::Bottom,
    stops: thumb_stops,
    menu: everything,
};

impl Links {
    pub fn read(ui: &AppWindow) -> Self {
        let model = ui.global::<Navigation>();
        let fit = usize::try_from(model.get_fit()).unwrap_or_default();
        let ids = ui.global::<Ids>();
        let tools: Vec<_> = shown(&model.get_tools()).collect();

        let (tools, folded) = if model.get_tools_in_menu() {
            (Vec::new(), tools)
        } else {
            (tools, Vec::new())
        };
        let more = ids.get_more();
        let bar: Vec<_> = shown(&ui.get_rail_top())
            .chain(shown(&ui.get_rail_bottom()))
            .collect();

        Self {
            places: shown(&model.get_places()).take(fit).collect(),
            others: shown(&model.get_places())
                .skip(fit)
                .chain(shown(&model.get_others()))
                .chain(folded)
                .collect(),
            tools,
            tall_bar: if bar.contains(&more) { Vec::new() } else { bar },
            more,
            profile: ids.get_avatar(),
        }
    }
}

fn shown(items: &ModelRc<NavItem>) -> impl Iterator<Item = i32> {
    items
        .iter()
        .filter(|item| !item.hidden)
        .map(|item| item.key)
}

pub fn in_line(links: &Links) -> Vec<i32> {
    links
        .places
        .iter()
        .chain([&links.more])
        .chain(&links.tools)
        .chain([&links.profile])
        .copied()
        .collect()
}

pub fn everything_else(links: &Links) -> Vec<i32> {
    links
        .others
        .iter()
        .chain(&links.tools)
        .chain([&links.profile])
        .copied()
        .collect()
}

pub fn beside(keys: &[i32], index: usize, aside_from: i32, direction: Direction) -> Option<usize> {
    let split = keys.iter().position(|&key| key == aside_from)?;
    let aside = keys.len() - split;

    match direction {
        Direction::Right if index < split => Some(split + index * aside / split),
        Direction::Left if index >= split && split > 0 => {
            Some(((index - split) * split).div_ceil(aside))
        }
        _ => None,
    }
}

pub fn others(links: &Links) -> Vec<i32> {
    links.others.clone()
}

fn thumb_stops(links: &Links) -> Vec<i32> {
    [links.more]
        .into_iter()
        .chain(links.tools.iter().copied())
        .collect()
}

fn everything(links: &Links) -> Vec<i32> {
    links
        .others
        .iter()
        .chain(links.places.iter().rev())
        .chain(&links.tools)
        .chain([&links.profile])
        .copied()
        .collect()
}

fn bar_stops(links: &Links) -> Vec<i32> {
    if links.tall_bar.is_empty() {
        return in_line(links);
    }

    links
        .tall_bar
        .iter()
        .chain([&links.profile])
        .copied()
        .collect()
}

pub fn in_use(ui: &AppWindow) -> &'static Look {
    let key = ui.global::<ShellLayout>().get_look();

    if key.is_empty() {
        return &BAR;
    }

    styles::fitting(ui, &key)
        .navigation
        .as_ref()
        .unwrap_or(&BAR)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(tall_bar: Vec<i32>) -> Links {
        Links {
            places: vec![0, 1],
            others: vec![35, 8],
            tools: vec![7, 22],
            tall_bar,
            more: 37,
            profile: 38,
        }
    }

    #[test]
    fn a_menu_with_two_columns_steps_to_the_entry_beside() {
        let keys = [0, 1, 2, 3, 20, 7];

        assert_eq!(beside(&keys, 0, 20, Direction::Right), Some(4));
        assert_eq!(beside(&keys, 3, 20, Direction::Right), Some(5));
        assert_eq!(beside(&keys, 4, 20, Direction::Left), Some(0));
        assert_eq!(beside(&keys, 5, 20, Direction::Left), Some(2));
        assert_eq!(beside(&keys, 5, 20, Direction::Right), None);
        assert_eq!(beside(&keys, 0, -1, Direction::Right), None);
    }

    #[test]
    fn a_menu_for_everything_ends_at_the_profile() {
        assert_eq!(everything_else(&links(Vec::new())), [35, 8, 7, 22, 38]);
    }

    #[test]
    fn the_bar_walks_its_visible_links_and_ends_at_the_profile() {
        assert_eq!((BAR.stops)(&links(Vec::new())), vec![0, 1, 37, 7, 22, 38]);
        assert_eq!((BAR.stops)(&links(vec![0, 1, 7])), vec![0, 1, 7, 38]);
        assert_eq!((BAR.menu)(&links(Vec::new())), vec![35, 8]);
    }
}
