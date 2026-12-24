use std::fmt::Write as _;

use akaru_app::{WatchEntry, WatchOrder, WatchState};

use super::*;
use crate::{FocusState, WatchOrderData, WatchOrderLabel, WatchOrderNode};

const NODE_W: f32 = 292.;
const NODE_H: f32 = 124.;
const REACH: f32 = 128.;
const ROW: f32 = 152.;
const PAD: f32 = 40.;

#[derive(Default)]
pub(super) struct State {
    scene: Rc<Scene>,
    generation: Cell<u64>,
    task: RefCell<Option<tokio::task::AbortHandle>>,
}

#[derive(Default)]
struct Scene {
    order: RefCell<Option<WatchOrder>>,
    urls: RefCell<Vec<(String, String)>>,
    art: RefCell<Vec<(Image, Image)>>,
    layout: RefCell<Layout>,
    camera: RefCell<Camera>,
    rows: Rc<VecModel<WatchOrderNode>>,
}

fn plural(count: u32, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

fn detail(entry: &WatchEntry, library_only: bool) -> String {
    let mut parts = Vec::new();

    if !library_only && !entry.format.is_empty() {
        parts.push(entry.format.clone());
    }
    if let Some(count) = entry
        .episodes
        .filter(|n| entry.format != "Movie" && (*n > 1 || library_only))
    {
        parts.push(plural(count, "episode", "episodes"));
    }
    if !entry.release.is_empty() {
        parts.push(entry.release.clone());
    }
    parts.join(" · ")
}

fn status(entry: &WatchEntry) -> String {
    let span = entry.library.as_ref().filter(|s| s.total > 0);
    match (entry.state(), span, entry.list) {
        (WatchState::Watched, Some(span), _) if span.watched >= span.total => "Watched".into(),
        (WatchState::Watched, ..) => "Completed".into(),
        (_, Some(span), _) if span.watched > 0 => {
            format!("{} of {} watched", span.watched, span.total)
        }
        (WatchState::Watching, _, Some(list)) if list.progress > 0 => match entry.episodes {
            Some(total) => format!("{} of {total} watched", list.progress),
            None => format!("{} watched", list.progress),
        },
        (WatchState::Watching, ..) => "Watching".into(),
        (_, Some(span), _) if !span.label.is_empty() => span.label.clone(),
        _ if entry.available || entry.library.is_some() => "In your library".into(),
        _ => "Not in your library".into(),
    }
}

fn summary(order: &WatchOrder) -> String {
    let main = order.main_count() as u32;
    let extras = order.entries.len() as u32 - main;
    let watched = order
        .entries
        .iter()
        .filter(|e| !e.extra() && e.state() == WatchState::Watched)
        .count() as u32;
    let mut parts = vec![if order.library_only {
        plural(main, "season", "seasons")
    } else {
        format!("{} in the main story", plural(main, "part", "parts"))
    }];

    if extras > 0 {
        parts.push(plural(extras, "extra", "extras"));
    }
    parts.push(format!("{watched} of {main} watched"));
    parts.join(" · ")
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    entry: usize,
    x: f32,
    y: f32,
}

struct Link {
    from: usize,
    to: usize,
    label: String,
    lane: bool,
}

#[derive(Default)]
struct Layout {
    places: Vec<Place>,
    links: Vec<Link>,
    size: (f32, f32),
}

fn point(path: &mut String, command: char, (x, y): (f32, f32)) {
    let _ = write!(path, "{command} {x:.1} {y:.1} ");
}

impl Layout {
    fn new(order: &WatchOrder, filter: i32) -> Self {
        let lane = order.main_count() > 0;
        let mut columns: Vec<(usize, Vec<usize>)> = Vec::new();

        for (index, entry) in order.entries.iter().enumerate() {
            if !lane || !entry.extra() {
                columns.push((index, Vec::new()));
                continue;
            }
            if filter == 1 {
                continue;
            }

            let anchor = entry
                .after
                .and_then(|step| {
                    columns
                        .iter()
                        .position(|(main, _)| order.entries[*main].step == Some(step))
                })
                .or(columns.len().checked_sub(1));
            match anchor {
                Some(column) => columns[column].1.push(index),
                None => columns.push((index, Vec::new())),
            }
        }

        let mut layout = Self::default();
        let mut x = 0.;
        let mut previous = None;

        for (main, extras) in &columns {
            let anchor = layout.places.len();

            layout.places.push(Place {
                entry: *main,
                x,
                y: 0.,
            });
            if let Some(from) = previous {
                layout.links.push(Link {
                    from,
                    to: anchor,
                    label: if order.library_only {
                        String::new()
                    } else {
                        "SEQUEL".into()
                    },
                    lane: true,
                });
            }
            previous = Some(anchor);
            if extras.is_empty() {
                x += NODE_W + REACH;
                continue;
            }

            let side = x + NODE_W + REACH;

            for (k, &extra) in extras.iter().enumerate() {
                let level = (k / 2 + 1) as f32;
                let y = if k % 2 == 0 { -level } else { level } * ROW;

                layout.links.push(Link {
                    from: anchor,
                    to: layout.places.len(),
                    label: order.entries[extra].relation.to_uppercase(),
                    lane: false,
                });
                layout.places.push(Place {
                    entry: extra,
                    x: side,
                    y,
                });
            }
            x = side + NODE_W + REACH;
        }

        let top = layout.places.iter().map(|p| p.y).fold(0., f32::min);
        let mut right: f32 = 0.;
        let mut bottom: f32 = 0.;

        for place in &mut layout.places {
            place.x += PAD;
            place.y += PAD + 14. - top;
            right = right.max(place.x + NODE_W);
            bottom = bottom.max(place.y + NODE_H);
        }
        layout.size = (right + PAD, bottom + PAD);
        layout
    }

    fn ends(&self, link: &Link) -> ((f32, f32), (f32, f32)) {
        let a = self.places[link.from];
        let b = self.places[link.to];
        (
            (a.x + NODE_W, a.y + NODE_H / 2.),
            (b.x - 2., b.y + NODE_H / 2.),
        )
    }

    fn paths(&self) -> (String, String, String, Vec<WatchOrderLabel>) {
        let mut lane = String::new();
        let mut branch = String::new();
        let mut arrows = String::new();
        let mut labels = Vec::new();

        for link in &self.links {
            let (start, end) = self.ends(link);

            let (dx, dy) = (end.0 - start.0, end.1 - start.1);

            let length = (dx * dx + dy * dy).sqrt();

            if length < 1. {
                continue;
            }

            let (ux, uy) = (dx / length, dy / length);
            let tip = end;

            let base = (tip.0 - ux * 10., tip.1 - uy * 10.);

            if link.lane {
                point(&mut lane, 'M', start);
                point(&mut lane, 'L', base);
            } else {
                let mut at = 0.;
                while at < length - 10. {
                    let stop = (at + 7.).min(length - 10.);

                    point(&mut branch, 'M', (start.0 + ux * at, start.1 + uy * at));
                    point(&mut branch, 'L', (start.0 + ux * stop, start.1 + uy * stop));
                    at += 12.;
                }
            }
            point(&mut arrows, 'M', tip);
            point(&mut arrows, 'L', (base.0 - uy * 5., base.1 + ux * 5.));
            point(&mut arrows, 'L', (base.0 + uy * 5., base.1 - ux * 5.));
            arrows.push_str("Z ");
            if !link.label.is_empty() {
                labels.push(WatchOrderLabel {
                    x: (start.0 + end.0) / 2.,
                    y: (start.1 + end.1) / 2.,
                    text: link.label.as_str().into(),
                });
            }
        }
        (lane, branch, arrows, labels)
    }

    fn navigate(&self, from: usize, direction: i32) -> usize {
        let count = self.places.len();
        let Some(place) = self.places.get(from) else {
            return 0;
        };

        if matches!(direction, 4 | 5) {
            return if direction == 4 {
                (from + 1) % count
            } else {
                (from + count - 1) % count
            };
        }

        let (x, y) = (place.x, place.y);
        self.places
            .iter()
            .enumerate()
            .filter_map(|(i, other)| {
                let (u, v) = (other.x, other.y);

                let (ahead, across) = match direction {
                    0 => (x - u, y - v),
                    1 => (u - x, y - v),
                    2 => (y - v, x - u),
                    3 => (v - y, x - u),
                    _ => return None,
                };
                (ahead > 1.).then_some(((ahead + 2. * across.abs()) as u32, i))
            })
            .min()
            .map_or(from, |(_, i)| i)
    }
}

struct Camera {
    view: (f32, f32),
    pan: (f32, f32),
    scale: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            view: (0., 0.),
            pan: (0., 0.),
            scale: 1.,
        }
    }
}

impl Camera {
    fn clamp(&mut self, layout: &Layout) {
        let axis = |pan: f32, view: f32, size: f32| {
            let space = view - size * self.scale;
            if space >= 0. {
                space / 2.
            } else {
                pan.clamp(space, 0.)
            }
        };

        self.pan = (
            axis(self.pan.0, self.view.0, layout.size.0),
            axis(self.pan.1, self.view.1, layout.size.1),
        );
    }

    fn shift(&mut self, layout: &Layout, (dx, dy): (f32, f32)) {
        if dx.is_finite() && dy.is_finite() {
            self.pan.0 += dx;
            self.pan.1 += dy;
            self.clamp(layout);
        }
    }

    fn center(&mut self, layout: &Layout, index: usize) {
        if let Some(place) = layout.places.get(index) {
            self.pan = (
                self.view.0 / 2. - (place.x + NODE_W / 2.) * self.scale,
                self.view.1 / 2. - (place.y + NODE_H / 2.) * self.scale,
            );
            self.clamp(layout);
        }
    }

    fn zoom(&mut self, layout: &Layout, step: i32) {
        if layout.places.is_empty() || self.view.0 <= 0. || self.view.1 <= 0. {
            return;
        }

        let old = self.scale;

        self.scale = if step == 0 {
            (self.view.0 / layout.size.0)
                .min(self.view.1 / layout.size.1)
                .clamp(0.25, 1.)
        } else {
            (old * if step > 0 { 1.2 } else { 1. / 1.2 }).clamp(0.25, 1.6)
        };

        let axis = |view: f32, pan: f32| view * 0.5 + (pan - view * 0.5) * self.scale / old;

        self.pan = (axis(self.view.0, self.pan.0), axis(self.view.1, self.pan.1));
        self.clamp(layout);
    }
}

fn node(
    order: &WatchOrder,
    place: &Place,
    next: Option<usize>,
    art: &[(Image, Image)],
) -> WatchOrderNode {
    let entry = &order.entries[place.entry];
    let (cover, banner) = art.get(place.entry).cloned().unwrap_or_default();
    WatchOrderNode {
        key: place.entry as i32,
        title: entry.title.as_str().into(),
        detail: detail(entry, order.library_only).into(),
        status: status(entry).into(),
        in_library: entry.available || entry.library.is_some(),
        state: match entry.state() {
            WatchState::Unwatched => 0,
            WatchState::Watching => 1,
            WatchState::Watched => 2,
        },
        current: entry.current,
        next: next == Some(place.entry),
        fraction: entry.fraction(),
        cover,
        banner,
        x: place.x,
        y: place.y,
        w: NODE_W,
        h: NODE_H,
    }
}

impl Scene {
    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<WatchOrderData>();

        data.set_nodes(ModelRc::from(self.rows.clone()));

        let scene = self.clone();
        let weak = ui.as_weak();

        data.on_release_scene(move || {
            if let Some(ui) = weak.upgrade() {
                let data = ui.global::<WatchOrderData>();

                if !data.get_open() {
                    scene.clear();
                    data.set_labels(ModelRc::default());
                    data.set_loading(false);
                }
            }
        });

        let weak = ui.as_weak();
        let scene = self.clone();

        data.on_resize(move |w, h| {
            let Some(ui) = weak.upgrade() else { return };

            if !(w.is_finite() && h.is_finite() && w > 0. && h > 0.) {
                return;
            }

            let data = ui.global::<WatchOrderData>();
            let mut camera = scene.camera.borrow_mut();

            if camera.view == (w, h) {
                return;
            }
            camera.view = (w, h);
            camera.center(&scene.layout.borrow(), data.get_focused().max(0) as usize);
            drop(camera);
            scene.publish_camera(&data);
        });

        let weak = ui.as_weak();
        let scene = self.clone();

        data.on_pan(move |dx, dy| {
            let Some(ui) = weak.upgrade() else { return };

            scene
                .camera
                .borrow_mut()
                .shift(&scene.layout.borrow(), (dx, dy));
            scene.publish_camera(&ui.global::<WatchOrderData>());
        });

        let weak = ui.as_weak();
        let scene = self.clone();

        data.on_zoom(move |step| {
            let Some(ui) = weak.upgrade() else { return };

            scene.camera.borrow_mut().zoom(&scene.layout.borrow(), step);
            scene.publish_camera(&ui.global::<WatchOrderData>());
        });

        let weak = ui.as_weak();
        let scene = self.clone();

        data.on_navigate(move |direction| {
            let Some(ui) = weak.upgrade() else { return };
            let data = ui.global::<WatchOrderData>();
            let layout = scene.layout.borrow();

            if layout.places.is_empty() {
                return;
            }

            let current = data.get_focused();
            let next = if current < 0 {
                0
            } else {
                layout.navigate(current as usize, direction)
            };

            data.set_focused(next as i32);
            ui.global::<FocusState>().set_visible(true);
            scene.camera.borrow_mut().center(&layout, next);
            drop(layout);
            scene.publish_camera(&data);
        });

        let weak = ui.as_weak();
        let scene = self.clone();

        data.on_change_filter(move |filter| {
            let Some(ui) = weak.upgrade() else { return };
            let data = ui.global::<WatchOrderData>();

            if filter == data.get_filter() || (filter == 1 && !data.get_has_extras()) {
                return;
            }

            let focused = scene.entry_at(data.get_focused());

            data.set_filter(filter);
            scene.publish(&data, focused);
        });
    }

    fn entry_at(&self, row: i32) -> Option<usize> {
        let row = usize::try_from(row).ok()?;
        self.layout
            .borrow()
            .places
            .get(row)
            .map(|place| place.entry)
    }

    fn publish_camera(&self, data: &WatchOrderData<'_>) {
        let camera = self.camera.borrow();

        data.set_pan_x(camera.pan.0);
        data.set_pan_y(camera.pan.1);
        data.set_scale(camera.scale);
    }

    fn publish(&self, data: &WatchOrderData<'_>, focus: Option<usize>) {
        let order = self.order.borrow();
        let Some(order) = order.as_ref() else { return };
        let layout = Layout::new(order, data.get_filter());
        let next = order.up_next();
        let art = self.art.borrow();

        let nodes = layout
            .places
            .iter()
            .map(|place| node(order, place, next, &art))
            .collect::<Vec<_>>();
        let position = |entry: usize| layout.places.iter().position(|p| p.entry == entry);

        let focused = focus
            .and_then(|entry| {
                position(entry).or_else(|| {
                    order.entries[entry]
                        .after
                        .and_then(|step| order.entries.iter().position(|e| e.step == Some(step)))
                        .and_then(position)
                })
            })
            .or_else(|| next.and_then(position))
            .or_else(|| {
                order
                    .entries
                    .iter()
                    .position(|e| e.current)
                    .and_then(position)
            })
            .map_or(if nodes.is_empty() { -1 } else { 0 }, |i| i as i32);
        let (lane, branch, arrows, labels) = layout.paths();

        data.set_graph_width(layout.size.0);
        data.set_graph_height(layout.size.1);
        data.set_lane_path(lane.into());
        data.set_branch_path(branch.into());
        data.set_arrow_path(arrows.into());
        data.set_labels(ModelRc::new(VecModel::from(labels)));
        self.rows.set_vec(nodes);
        data.set_focused(focused);

        let mut camera = self.camera.borrow_mut();

        camera.scale = 1.;
        camera.center(&layout, focused.max(0) as usize);
        drop(camera);
        self.layout.replace(layout);
        self.publish_camera(data);
    }

    fn install(&self, data: &WatchOrderData<'_>, order: WatchOrder, ctx: Option<&Context>) {
        let load = |entry: &WatchEntry, path: Option<&str>, kind: Kind| {
            let Some(ctx) = ctx else {
                return (String::new(), Image::default());
            };
            let store = &ctx.cards.artwork;
            let url = store.key(&entry.key, path, kind);

            let image = if ctx.sample.get() {
                store.cached(&url)
            } else {
                store.image(&url, kind)
            };
            (url, image)
        };
        let (urls, art): (Vec<_>, Vec<_>) = order
            .entries
            .iter()
            .map(|entry| {
                let (cover_url, cover) = load(entry, entry.cover.as_deref(), Kind::Cover);
                let (banner_url, banner) = load(entry, entry.banner.as_deref(), Kind::Banner);
                ((cover_url, banner_url), (cover, banner))
            })
            .unzip();

        self.urls.replace(urls);
        self.art.replace(art);
        data.set_heading(order.title.as_str().into());
        data.set_summary(summary(&order).into());
        data.set_has_extras(order.entries.iter().any(WatchEntry::extra));
        data.set_filter(0);
        data.set_status(
            if order.library_only {
                "Seasons in your library · No AniList match yet. Choose Fix match to pick one"
            } else if order.partial {
                "From AniList · Some related titles couldn’t be loaded"
            } else {
                "From AniList · Sequels run left to right, side stories branch off"
            }
            .into(),
        );
        self.order.replace(Some(order));
        self.publish(data, None);
    }

    fn clear(&self) {
        self.order.take();
        self.urls.borrow_mut().clear();
        self.art.borrow_mut().clear();
        self.layout.take();
        self.rows.set_vec(Vec::new());
    }

    fn set_art(&self, url: &str, image: &Image) -> bool {
        let mut touched = Vec::new();

        {
            let urls = self.urls.borrow();
            let mut art = self.art.borrow_mut();
            for (index, (cover, banner)) in urls.iter().enumerate() {
                let Some(slot) = art.get_mut(index) else {
                    continue;
                };

                if !cover.is_empty() && cover == url {
                    slot.0 = image.clone();
                    touched.push(index);
                }
                if !banner.is_empty() && banner == url {
                    slot.1 = image.clone();
                    touched.push(index);
                }
            }
        }
        if touched.is_empty() {
            return false;
        }

        let art = self.art.borrow();

        for row in 0..self.rows.row_count() {
            if let Some(mut data) = self.rows.row_data(row)
                && let Ok(index) = usize::try_from(data.key)
                && touched.contains(&index)
            {
                (data.cover, data.banner) = art[index].clone();
                self.rows.set_row_data(row, data);
            }
        }
        true
    }

    fn entry(&self, row: i32) -> Option<WatchEntry> {
        let index = self.entry_at(row)?;
        self.order
            .borrow()
            .as_ref()
            .and_then(|order| order.entries.get(index).cloned())
    }
}

impl TitleController {
    pub(super) fn connect_order(&self, ui: &AppWindow) {
        let data = ui.global::<WatchOrderData>();

        data.set_open(false);
        data.set_enabled(
            self.card.borrow().kind != TitleKind::Manga
                && self.ctx.app.supports_watch_order(&self.key),
        );
        self.order.scene.connect(ui);

        let weak = self.me.clone();

        data.on_launch(move || {
            if let Some(page) = weak.upgrade() {
                page.launch_order();
            }
        });

        let weak = self.me.clone();

        data.on_dismiss(move || {
            if let Some(page) = weak.upgrade() {
                page.dismiss_order();
            }
        });

        let weak = self.me.clone();

        data.on_open_entry(move |row| {
            if let Some(page) = weak.upgrade()
                && let Some(entry) = page.order.scene.entry(row)
            {
                page.open_entry(entry);
            }
        });

        let weak = self.me.clone();

        data.on_play_entry(move |row| {
            let Some(page) = weak.upgrade() else { return };
            let Some(entry) = page.order.scene.entry(row) else {
                return;
            };
            match entry.library.as_ref().and_then(|span| span.next.clone()) {
                Some(card) => {
                    page.dismiss_order();
                    page.play_copy(card, None);
                }
                None => page.open_entry(entry),
            }
        });
    }

    fn open_entry(&self, entry: WatchEntry) {
        self.dismiss_order();

        let season = entry
            .library
            .as_ref()
            .and_then(|span| span.season.clone())
            .filter(|_| entry.current || matches!(entry.key, TitleKey::Server { .. }))
            .unwrap_or_else(|| entry.key.clone());
        if let Some(index) = self.seasons.borrow().iter().position(|s| s.key == season) {
            if let Some(ui) = self.ctx.ui.upgrade() {
                ui.global::<TitleData>().set_season(index as i32);
                self.bind_episodes(index);
            }
        } else if entry.key != self.key && !(entry.current && entry.library.is_some()) {
            self.ctx.open(Page::Title(entry.key));
        }
    }

    pub(super) fn dismiss_order(&self) {
        self.order
            .generation
            .set(self.order.generation.get().wrapping_add(1));
        if let Some(task) = self.order.task.take() {
            task.abort();
        }
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<WatchOrderData>();

            if data.get_open() {
                data.set_open(false);
                ui.invoke_reclaim_keys();
            }
        }
    }

    pub(super) fn launch_order(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<WatchOrderData>();

        if !data.get_enabled() || data.get_open() {
            return;
        }
        self.dismiss_order();
        self.order.scene.clear();
        data.set_filter(0);
        data.set_has_extras(false);
        data.set_status(SharedString::new());
        data.set_summary(SharedString::new());
        data.set_labels(ModelRc::default());
        data.set_heading(self.card.borrow().title.as_str().into());
        data.set_focused(-1);
        data.set_loading(true);
        data.set_open(true);

        let generation = self.order.generation.get();
        let app = self.ctx.app.clone();
        let profile = app.active_profile().map(|p| p.id);
        let key = self.key.clone();
        let weak = self.me.clone();

        self.order.task.replace(Some(self.ctx.spawn(
            async move { app.watch_order(&key).await },
            move |result| {
                let Some(page) = weak
                    .upgrade()
                    .filter(|p| p.order.generation.get() == generation)
                else {
                    return;
                };

                page.order.task.take();
                if profile != page.ctx.app.active_profile().map(|p| p.id) {
                    page.dismiss_order();
                    return;
                }

                let Some(ui) = page.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<WatchOrderData>();

                if !data.get_open() {
                    return;
                }
                data.set_loading(false);
                if let Some(order) = result.filter(|o| !o.entries.is_empty()) {
                    page.order.scene.install(&data, order, Some(&page.ctx));
                } else {
                    data.set_status(
                        if page.ctx.is_offline() {
                            "Offline mode is on. Turn it off to see the watch order."
                        } else {
                            "No related seasons, movies or specials found."
                        }
                        .into(),
                    );
                }
            },
        )));
    }

    pub(super) fn order_art(&self, url: &str, image: &Image) {
        self.order.scene.set_art(url, image);
    }

    pub(super) fn order_key(&self, ui: &AppWindow, pressed: &Pressed) -> bool {
        use akaru_focus::Key;

        let data = ui.global::<WatchOrderData>();

        if !data.get_open() {
            return false;
        }
        match pressed.focus_key() {
            Key::Escape | Key::GoBack => data.invoke_dismiss(),
            Key::Enter | Key::Space => data.invoke_open_entry(data.get_focused()),
            Key::Left => data.invoke_navigate(0),
            Key::Right => data.invoke_navigate(1),
            Key::Up => data.invoke_navigate(2),
            Key::Down => data.invoke_navigate(3),
            Key::Tab => data.invoke_navigate(if pressed.modifiers.shift { 5 } else { 4 }),
            _ => match pressed.text.as_str() {
                "p" | "P" => data.invoke_play_entry(data.get_focused()),
                "+" | "=" => data.invoke_zoom(1),
                "-" => data.invoke_zoom(-1),
                "0" => data.invoke_zoom(0),
                "1" => data.invoke_change_filter(0),
                "2" => data.invoke_change_filter(1),
                _ => (),
            },
        }
        true
    }
}

#[cfg(test)]
pub(crate) fn fixture(ui: &AppWindow, order: WatchOrder) -> Rc<dyn Fn(usize, Image, Image)> {
    let scene = Rc::new(Scene::default());
    let data = ui.global::<WatchOrderData>();

    scene.connect(ui);
    data.set_enabled(true);
    data.set_open(true);
    data.set_loading(false);

    let count = order.entries.len();

    scene.install(&data, order, None);
    scene.urls.replace(
        (0..count)
            .map(|i| (format!("cover-{i}"), format!("banner-{i}")))
            .collect(),
    );
    Rc::new(move |index, cover, banner| {
        scene.set_art(&format!("cover-{index}"), &cover);
        scene.set_art(&format!("banner-{index}"), &banner);
    })
}
