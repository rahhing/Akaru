use slint::{ComponentHandle, Model, ModelRc};

use crate::{AppWindow, Ids, NavItem, Navigation, NavigationEdge, ShellLayout};

pub struct Look {
    pub key: &'static str,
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
    key: "",
    edge: NavigationEdge::Top,
    stops: bar_stops,
    menu: others,
};

const LOOKS: &[Look] = &[BAR];

impl Links {
    pub fn read(ui: &AppWindow) -> Self {
        let model = ui.global::<Navigation>();
        let fit = usize::try_from(model.get_fit()).unwrap_or_default();
        let ids = ui.global::<Ids>();
        let more = ids.get_more();
        let bar: Vec<_> = shown(&ui.get_rail_top())
            .chain(shown(&ui.get_rail_bottom()))
            .collect();

        Self {
            places: shown(&model.get_places()).take(fit).collect(),
            others: shown(&model.get_places())
                .skip(fit)
                .chain(shown(&model.get_others()))
                .collect(),
            tools: shown(&model.get_tools()).collect(),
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

pub fn others(links: &Links) -> Vec<i32> {
    links.others.clone()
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

pub fn named(key: &str) -> &'static Look {
    LOOKS
        .iter()
        .find(|look| look.key == key)
        .unwrap_or(&LOOKS[0])
}

pub fn in_use(ui: &AppWindow) -> &'static Look {
    named(&ui.global::<ShellLayout>().get_look())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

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
    fn the_bar_walks_its_visible_links_and_ends_at_the_profile() {
        assert_eq!((BAR.stops)(&links(Vec::new())), vec![0, 1, 37, 7, 22, 38]);
        assert_eq!((BAR.stops)(&links(vec![0, 1, 7])), vec![0, 1, 7, 38]);
        assert_eq!((BAR.menu)(&links(Vec::new())), vec![35, 8]);
    }

    #[test]
    fn an_unknown_look_falls_back_to_the_bar() {
        let keys: HashSet<_> = LOOKS.iter().map(|look| look.key).collect();

        assert_eq!(keys.len(), LOOKS.len());
        assert_eq!(named("removed").key, BAR.key);
    }
}
