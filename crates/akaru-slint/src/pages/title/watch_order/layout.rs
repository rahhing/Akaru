//! Coordinates are logical pixels. A rooted spanning tree keeps cross-links
//! and provider cycles from drawing through unrelated cards.
use akaru_app::WatchOrder;
use std::collections::VecDeque;

pub(super) const W: f32 = 236.;
pub(super) const H: f32 = 96.;
const DX: f32 = 288.;
const DY: f32 = 132.;
const PAD: f32 = 24.;
pub(super) type Point = (f32, f32);
#[derive(Default)]
pub(super) struct Layout {
    pub nodes: Vec<Point>,
    pub lines: Vec<(f32, f32, f32, f32)>,
    pub labels: Vec<String>,
    pub size: Point,
    order: Vec<usize>,
}
fn inverse(kind: &str) -> &str {
    match kind {
        "Prequel" => "Sequel",
        "Sequel" => "Prequel",
        "Parent" => "Side story",
        "Side story" => "Parent",
        "Alternative" => "Alternative",
        _ => "Related",
    }
}
fn priority(kind: &str) -> u8 {
    match kind {
        "Sequel" | "Prequel" => 0,
        "Parent" | "Side story" => 1,
        _ => 2,
    }
}
impl Layout {
    pub fn new(graph: &WatchOrder, release: bool) -> Self {
        let n = graph.nodes.len();
        if n == 0 {
            return Self::default();
        }
        let mut links = vec![Vec::new(); n];
        for edge in &graph.edges {
            if edge.from < n && edge.to < n && edge.from != edge.to {
                links[edge.from].push((edge.to, edge.kind.as_str()));
                links[edge.to].push((edge.from, inverse(&edge.kind)));
            }
        }
        let date = |i: usize| {
            let node = &graph.nodes[i];
            (
                node.release.is_empty(),
                node.release.as_str(),
                node.title.as_str(),
                i,
            )
        };
        for neighbors in &mut links {
            if graph.nodes[0].format == "Series" {
                neighbors.sort_unstable_by_key(|&(i, _)| i);
            } else {
                neighbors.sort_unstable_by_key(|&(i, kind)| (priority(kind), date(i), kind));
            }
        }
        let mut labels = vec![String::new(); n];
        labels[0] = "This title".into();
        let mut children = vec![Vec::new(); n];
        let mut cols = vec![0i32; n];
        let mut seen = vec![false; n];
        let mut roots = Vec::new();
        for start in 0..n {
            if seen[start] {
                continue;
            }
            roots.push(start);
            let mut queue = VecDeque::from([start]);
            seen[start] = true;
            while let Some(parent) = queue.pop_front() {
                for &(i, kind) in &links[parent] {
                    if std::mem::replace(&mut seen[i], true) {
                        continue;
                    }
                    labels[i] = kind.to_owned();
                    let left = cols[parent] < 0
                        || (cols[parent] == 0 && matches!(kind, "Prequel" | "Parent"));
                    cols[i] = cols[parent] + if left { -1 } else { 1 };
                    children[parent].push(i);
                    queue.push_back(i);
                }
            }
        }
        let mut result = Self {
            nodes: vec![(PAD, PAD); n],
            labels,
            order: (0..n).collect(),
            ..Self::default()
        };
        if release {
            result.order.sort_unstable_by_key(|&i| date(i));
            for (row, &i) in result.order.iter().enumerate() {
                result.nodes[i].1 += row as f32 * DY;
            }
        } else {
            // The first child continues its parent's lane. Subsequent
            // subtrees occupy disjoint rows; left and right can reuse rows.
            fn place(
                i: usize,
                row: usize,
                cols: &[i32],
                children: &[Vec<usize>],
                nodes: &mut [Point],
            ) -> usize {
                nodes[i].1 = PAD + row as f32 * DY;
                let mut end = [row; 2];
                for &child in &children[i] {
                    let slot = usize::from(cols[child] > 0);
                    end[slot] = place(child, end[slot], cols, children, nodes);
                }
                (row + 1).max(end[0]).max(end[1])
            }
            let left = cols.iter().copied().min().unwrap_or_default();
            let mut row = 0;
            for root in roots {
                row = place(root, row, &cols, &children, &mut result.nodes);
            }
            for (point, col) in result.nodes.iter_mut().zip(cols) {
                point.0 = PAD + (col - left) as f32 * DX;
            }
            for (i, kids) in children.iter().enumerate() {
                let (x, y) = result.nodes[i];
                let mid = y + H / 2.;
                for &kid in kids {
                    let (u, v) = result.nodes[kid];
                    let target = v + H / 2.;
                    let start = x.min(u) + W;
                    let gap = DX - W;
                    let elbow = start + gap / 2.;
                    if target == mid {
                        result.lines.push((start, mid - 1., gap, 2.));
                    } else {
                        result
                            .lines
                            .push((elbow - 1., mid - 1., 2., target - mid + 2.));
                        result.lines.push((
                            if x < u { elbow } else { start },
                            target - 1.,
                            gap / 2.,
                            2.,
                        ));
                    }
                }
            }
            result
                .order
                .sort_by(|&a, &b| result.nodes[a].partial_cmp(&result.nodes[b]).unwrap());
        }
        for &(x, y) in &result.nodes {
            result.size.0 = result.size.0.max(x + W + PAD);
            result.size.1 = result.size.1.max(y + H + PAD);
        }
        result
    }
    pub fn navigate(&self, from: usize, dir: i32) -> usize {
        let Some(&(x, y)) = self.nodes.get(from) else {
            return 0;
        };
        if matches!(dir, 4 | 5) {
            let slot = self
                .order
                .iter()
                .position(|&i| i == from)
                .unwrap_or_default();
            let n = self.order.len();
            return self.order[(slot + if dir == 4 { 1 } else { n - 1 }) % n];
        }
        self.nodes
            .iter()
            .enumerate()
            .filter_map(|(i, &(u, v))| {
                let (ahead, across) = match dir {
                    0 => (x - u, y - v),
                    1 => (u - x, y - v),
                    2 => (y - v, x - u),
                    3 => (v - y, x - u),
                    _ => return None,
                };
                (ahead > 0.).then_some((((ahead + 2. * across.abs()) as u32), i))
            })
            .min()
            .map_or(from, |(_, i)| i)
    }
}

pub(super) struct Camera {
    pub view: Point,
    pub pan: Point,
    pub scale: f32,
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
        let axis = |p: f32, v: f32, size: f32| {
            let space = v - size * self.scale;
            if space >= 0. {
                space / 2.
            } else {
                p.clamp(space, 0.)
            }
        };
        self.pan = (
            axis(self.pan.0, self.view.0, layout.size.0),
            axis(self.pan.1, self.view.1, layout.size.1),
        )
    }
    pub fn shift(&mut self, l: &Layout, (dx, dy): Point) {
        if dx.is_finite() && dy.is_finite() {
            self.pan.0 += dx;
            self.pan.1 += dy;
            self.clamp(l);
        }
    }
    pub fn center(&mut self, l: &Layout, i: usize) {
        if let Some(&(x, y)) = l.nodes.get(i) {
            self.pan = (
                self.view.0 / 2. - (x + W / 2.) * self.scale,
                self.view.1 / 2. - (y + H / 2.) * self.scale,
            );
            self.clamp(l);
        }
    }
    pub fn zoom(&mut self, l: &Layout, step: i32) {
        if l.nodes.is_empty() || self.view.0 <= 0. || self.view.1 <= 0. {
            return;
        }
        let old = self.scale;
        self.scale = if step == 0 {
            (self.view.0 / l.size.0).min(self.view.1 / l.size.1).min(1.)
        } else {
            (old * if step > 0 { 1.25 } else { 0.8 }).clamp(0.05, 1.5)
        };
        let axis = |v: f32, p: f32| v * 0.5 + (p - v * 0.5) * self.scale / old;
        self.pan = (axis(self.view.0, self.pan.0), axis(self.view.1, self.pan.1));
        self.clamp(l);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use akaru_app::{CustomItemId, ExtensionId, TitleKey, WatchEdge, WatchNode};
    fn graph(n: usize) -> WatchOrder {
        let nodes = (0..n)
            .map(|i| WatchNode {
                key: TitleKey::Custom {
                    source: ExtensionId::new("fixture"),
                    item: CustomItemId::new(i.to_string()),
                },
                title: format!("Title {i}"),
                format: "Anime".into(),
                release: String::new(),
                progress: String::new(),
                available: false,
                cover: None,
            })
            .collect();
        WatchOrder {
            nodes,
            ..Default::default()
        }
    }
    fn edge(from: usize, to: usize, kind: &str) -> WatchEdge {
        WatchEdge {
            from,
            to,
            kind: kind.into(),
        }
    }
    #[test]
    fn watch_order_branches_are_stable_across_cycles_diamonds_and_disconnected_nodes() {
        let mut g = graph(9);
        g.edges = vec![
            edge(0, 1, "Prequel"),
            edge(0, 2, "Sequel"),
            edge(0, 3, "Side story"),
            edge(2, 4, "Sequel"),
            edge(3, 4, "Side story"),
            edge(1, 5, "Prequel"),
            edge(1, 6, "Alternative"),
            edge(2, 0, "Prequel"),
            edge(4, 4, "Alternative"),
            edge(4, 100, "Alternative"),
            edge(7, 8, "Sequel"),
        ];
        let l = Layout::new(&g, false);
        g.edges.reverse();
        let other = Layout::new(&g, false);
        assert_eq!(l.nodes, other.nodes);
        assert_eq!(l.lines, other.lines);
        assert_eq!(l.navigate(0, 0), 1);
        assert_eq!(l.navigate(0, 1), 2);
        assert_eq!(l.navigate(2, 3), 3);
        assert_eq!(l.navigate(3, 2), 2);
        for (i, &(x, y)) in l.nodes.iter().enumerate() {
            assert_eq!(l.navigate(l.navigate(i, 4), 5), i);
            for &(u, v) in &l.nodes[..i] {
                assert!((x - u).abs() >= W || (y - v).abs() >= H);
            }
            for &(u, v, w, h) in &l.lines {
                assert!(u + w <= x || v + h <= y || u >= x + W || v >= y + H);
            }
        }
    }
    #[test]
    fn watch_order_release_keeps_undated_items_last_and_season_numbers_in_provider_order() {
        let mut g = graph(4);
        g.nodes[0].release = "2022-01".into();
        g.nodes[2].release = "1999".into();
        g.nodes[3].release = "2021-12-01".into();
        g.edges = (1..4).map(|i| edge(0, i, "Season")).collect();
        let l = Layout::new(&g, true);
        assert!(l.lines.is_empty());
        assert_eq!(l.order, vec![2, 3, 0, 1]);
        g.nodes[0].format = "Series".into();
        let l = Layout::new(&g, false);
        assert_eq!(l.order, vec![0, 1, 2, 3]);
    }
    #[test]
    fn watch_order_camera_clamps_fits_and_reveals_far_nodes() {
        for chain in [true, false] {
            let mut g = graph(48);
            g.edges = (1..48)
                .map(|i| edge(if chain { i - 1 } else { 0 }, i, "Sequel"))
                .collect();
            let l = Layout::new(&g, false);
            let mut cam = Camera {
                view: (928., 424.),
                ..Default::default()
            };
            cam.center(&l, 47);
            let (x, y) = l.nodes[47];
            assert!(
                x + cam.pan.0 >= 0.
                    && y + cam.pan.1 >= 0.
                    && x + W + cam.pan.0 <= 928.
                    && y + H + cam.pan.1 <= 424.
            );
            cam.shift(&l, (f32::MAX, f32::MAX));
            assert!(cam.pan.0 >= 0. && cam.pan.1 >= 0.);
            let before = cam.pan;
            cam.shift(&l, (f32::NAN, 0.));
            assert_eq!(before, cam.pan);
            cam.zoom(&l, 0);
            assert!(cam.scale * l.size.0 <= 928.01 && cam.scale * l.size.1 <= 424.01);
            for _ in 0..50 {
                cam.zoom(&l, 1);
            }
            assert_eq!(cam.scale, 1.5);
        }
    }
}
