mod layout;
use super::*;
use crate::{WatchOrderData, WatchOrderLine, WatchOrderNode};
use akaru_app::WatchOrder;
use layout::{Camera, Layout};

#[derive(Default)]
pub(super) struct State {
    scene: Rc<Scene>,
    generation: Cell<u64>,
    task: RefCell<Option<tokio::task::AbortHandle>>,
}
#[derive(Default)]
struct Scene {
    graph: RefCell<Option<WatchOrder>>,
    layout: RefCell<Layout>,
    camera: RefCell<Camera>,
    urls: RefCell<Vec<String>>,
    rows: Rc<VecModel<WatchOrderNode>>,
}
impl Scene {
    fn connect(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<WatchOrderData>();
        data.set_nodes(ModelRc::from(self.rows.clone()));
        let weak = ui.as_weak();
        let scene = self.clone();
        data.on_resize(move |w, h| {
            if let Some(ui) = weak.upgrade()
                && w.is_finite()
                && h.is_finite()
                && w > 0.
                && h > 0.
            {
                let data = ui.global::<WatchOrderData>();
                let mut cam = scene.camera.borrow_mut();
                if cam.view == (w, h) {
                    return;
                }
                cam.view = (w, h);
                cam.center(&scene.layout.borrow(), data.get_focused() as usize);
                drop(cam);
                scene.publish(&data);
            }
        });
        let weak = ui.as_weak();
        let scene = self.clone();
        data.on_pan(move |dx, dy| {
            if let Some(ui) = weak.upgrade() {
                scene
                    .camera
                    .borrow_mut()
                    .shift(&scene.layout.borrow(), (dx, dy));
                scene.publish(&ui.global::<WatchOrderData>());
            }
        });
        let weak = ui.as_weak();
        let scene = self.clone();
        data.on_zoom(move |step| {
            if let Some(ui) = weak.upgrade() {
                scene.camera.borrow_mut().zoom(&scene.layout.borrow(), step);
                scene.publish(&ui.global::<WatchOrderData>());
            }
        });
        let weak = ui.as_weak();
        let scene = self.clone();
        data.on_navigate(move |dir| {
            if let Some(ui) = weak.upgrade() {
                let data = ui.global::<WatchOrderData>();
                let layout = scene.layout.borrow();
                if layout.nodes.is_empty() {
                    return;
                }
                let i = layout.navigate(data.get_focused() as usize, dir);
                data.set_focused(i as i32);
                scene.camera.borrow_mut().center(&layout, i);
                scene.publish(&data);
            }
        });
        let weak = ui.as_weak();
        let scene = self.clone();
        data.on_change_mode(move |mode| {
            if let Some(ui) = weak.upgrade() {
                let data = ui.global::<WatchOrderData>();
                if mode == 0 || mode == 1 && data.get_can_release() {
                    scene.arrange(&data, mode);
                }
            }
        });
    }

    fn publish(&self, data: &WatchOrderData<'_>) {
        let cam = self.camera.borrow();
        data.set_pan_x(cam.pan.0);
        data.set_pan_y(cam.pan.1);
        data.set_scale(cam.scale);
    }

    fn install(&self, data: &WatchOrderData<'_>, graph: WatchOrder, ctx: Option<&Context>) {
        let mut urls = Vec::new();
        let rows: Vec<_> = graph
            .nodes
            .iter()
            .enumerate()
            .map(|(i, node)| {
                let mut url = String::new();
                let art = ctx
                    .map(|ctx| {
                        let store = &ctx.cards.artwork;
                        url = store.key(&node.key, node.cover.as_deref(), Kind::Cover);
                        if ctx.offline.get() {
                            store.cached(&url)
                        } else {
                            store.image(&url, Kind::Cover)
                        }
                    })
                    .unwrap_or_default();
                urls.push(url);
                WatchOrderNode {
                    key: i as i32,
                    current: i == 0,
                    title: node.title.as_str().into(),
                    format: node.format.as_str().into(),
                    release: node.release.as_str().into(),
                    progress: node.progress.as_str().into(),
                    available: node.available,
                    art,
                    ..Default::default()
                }
            })
            .collect();
        data.set_can_release(
            graph.nodes.iter().any(|n| !n.release.is_empty()) && graph.nodes.len() > 1,
        );
        data.set_can_chronology(false);
        data.set_heading(graph.nodes[0].title.as_str().into());
        data.set_focused(0);
        self.graph.replace(Some(graph));
        self.urls.replace(urls);
        self.rows.set_vec(rows);
        self.arrange(data, 0);
    }
    fn arrange(&self, data: &WatchOrderData<'_>, mode: i32) {
        let graph = self.graph.borrow();
        let Some(g) = graph.as_ref() else { return };
        let layout = Layout::new(g, mode == 1);
        for (i, &(x, y)) in layout.nodes.iter().enumerate() {
            if let Some(mut row) = self.rows.row_data(i) {
                row.x = x;
                row.y = y;
                row.relation = if mode == 1 && g.nodes[i].release.is_empty() {
                    "Date unknown".into()
                } else {
                    layout.labels[i].as_str().into()
                };
                self.rows.set_row_data(i, row);
            }
        }
        let lines: Vec<_> = layout
            .lines
            .iter()
            .map(|&(x, y, w, h)| WatchOrderLine { x, y, w, h })
            .collect();
        data.set_lines(ModelRc::new(VecModel::from(lines)));
        let note = if g.nodes.len() == 1 {
            "No related titles found"
        } else if mode == 1 {
            "Release dates · Unknown dates last"
        } else if g.nodes[0].format == "Series" {
            "Library seasons · Specials shown separately"
        } else {
            "Related titles · Not a story timeline"
        };
        data.set_status(if g.partial {
            format!("{note} · Partial results").into()
        } else {
            note.into()
        });
        data.set_mode(mode);
        let mut cam = self.camera.borrow_mut();
        cam.scale = 1.;
        cam.center(&layout, data.get_focused() as usize);
        drop(cam);
        self.layout.replace(layout);
        self.publish(data);
    }
    fn clear(&self) {
        self.graph.take();
        self.layout.take();
        self.urls.borrow_mut().clear();
        self.rows.set_vec(Vec::new());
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
        data.on_open_node(move |i| {
            let Some(page) = weak.upgrade() else { return };
            let key = page
                .order
                .scene
                .graph
                .borrow()
                .as_ref()
                .and_then(|g| g.nodes.get(i as usize))
                .map(|n| n.key.clone());
            if let Some(key) = key {
                page.dismiss_order();
                if let Some(index) = page.seasons.iter().position(|season| season.key == key) {
                    if let Some(ui) = page.ctx.ui.upgrade() {
                        ui.global::<TitleData>().set_season(index as i32);
                        page.bind_episodes(index);
                    }
                } else if i != 0 && key != page.key {
                    page.ctx.open(Page::Title(key));
                }
            }
        });
    }

    pub(super) fn dismiss_order(&self) {
        self.order
            .generation
            .set(self.order.generation.get().wrapping_add(1));
        if let Some(task) = self.order.task.take() {
            task.abort();
        }
        self.order.scene.clear();
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<WatchOrderData>();
            if data.get_open() {
                data.set_open(false);
                ui.invoke_reclaim_keys();
            }
            data.set_lines(ModelRc::default());
            data.set_loading(false);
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
        data.set_mode(0);
        data.set_can_release(false);
        data.set_can_chronology(false);
        data.set_status(SharedString::new());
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
                if let Some(graph) = result.filter(|g| !g.nodes.is_empty()) {
                    page.order.scene.install(&data, graph, Some(&page.ctx));
                } else {
                    data.set_status(
                        if page.ctx.offline.get() {
                            "Watch order unavailable offline"
                        } else {
                            "No watch order available"
                        }
                        .into(),
                    );
                }
            },
        )));
    }
    pub(super) fn order_art(&self, url: &str, image: &Image) {
        let scene = &self.order.scene;
        for (i, path) in scene.urls.borrow().iter().enumerate() {
            if !path.is_empty()
                && path == url
                && let Some(mut row) = scene.rows.row_data(i)
            {
                row.art = image.clone();
                scene.rows.set_row_data(i, row);
            }
        }
    }
    pub(super) fn order_key(&self, ui: &AppWindow, pressed: &Pressed) -> bool {
        use akaru_focus::Key;
        let data = ui.global::<WatchOrderData>();
        if !data.get_open() {
            return false;
        }
        match pressed.focus_key() {
            Key::Escape | Key::GoBack => data.invoke_dismiss(),
            Key::Enter | Key::Space => data.invoke_open_node(data.get_focused()),
            Key::Left => data.invoke_navigate(0),
            Key::Right => data.invoke_navigate(1),
            Key::Up => data.invoke_navigate(2),
            Key::Down => data.invoke_navigate(3),
            Key::Tab => data.invoke_navigate(if pressed.modifiers.shift { 5 } else { 4 }),
            _ => match pressed.text.as_str() {
                "+" | "=" => data.invoke_zoom(1),
                "-" => data.invoke_zoom(-1),
                "0" => data.invoke_zoom(0),
                _ => (),
            },
        }
        true
    }
}

#[cfg(test)]
pub(crate) fn fixture(ui: &AppWindow, graph: WatchOrder) {
    let scene = Rc::new(Scene::default());
    let data = ui.global::<WatchOrderData>();
    scene.connect(ui);
    data.set_enabled(true);
    data.set_open(true);
    data.set_loading(false);
    scene.install(&data, graph, None);
}
