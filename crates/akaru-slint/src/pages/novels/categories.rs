use std::collections::BTreeMap;

use akaru_app::NovelCategory;

pub(super) struct Categories {
    indices: BTreeMap<String, usize>,
    parents: Vec<Option<usize>>,
    pub roots: Vec<usize>,
}

impl Categories {
    pub fn new(categories: &[NovelCategory]) -> Self {
        let indices = categories
            .iter()
            .enumerate()
            .map(|(index, category)| (category.id.clone(), index))
            .collect::<BTreeMap<_, _>>();
        let mut roots = Vec::new();
        let mut parents = Vec::new();

        for (index, category) in categories.iter().enumerate() {
            let parent = category
                .parent
                .as_ref()
                .and_then(|id| indices.get(id).copied())
                .filter(|&parent| categories[parent].parent.is_none());

            if parent.is_none() {
                roots.push(index);
            }
            parents.push(parent);
        }

        Self {
            indices,
            parents,
            roots,
        }
    }

    pub fn index(&self, id: Option<&str>) -> Option<usize> {
        self.indices.get(id?).copied()
    }

    pub fn lineage(&self, index: usize) -> impl Iterator<Item = usize> {
        std::iter::once(index).chain(self.parents[index])
    }

    pub fn root(&self, index: usize) -> usize {
        self.parents[index].unwrap_or(index)
    }

    pub fn parts(&self, root: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(root).chain(
            self.parents
                .iter()
                .enumerate()
                .filter_map(move |(index, parent)| (*parent == Some(root)).then_some(index)),
        )
    }

    pub fn includes(&self, selected: usize, category: Option<&str>) -> bool {
        self.index(category)
            .is_some_and(|index| index == selected || self.parents[index] == Some(selected))
    }

    pub fn initial(
        &self,
        history: Option<&str>,
        saved: Option<&str>,
        resume: Option<&str>,
    ) -> Option<usize> {
        [history, saved, resume]
            .into_iter()
            .find_map(|id| self.index(id))
            .or_else(|| self.roots.first().copied())
    }
}

#[cfg(test)]
mod tests {
    use akaru_app::NovelCategory;
    use serde_json::json;

    use super::Categories;

    fn categories(rows: &[(&str, Option<&str>)]) -> Categories {
        let categories = rows
            .iter()
            .map(|(id, parent)| {
                serde_json::from_value::<NovelCategory>(
                    json!({"id": id, "title": id, "parent": parent}),
                )
                .unwrap()
            })
            .collect::<Vec<_>>();

        Categories::new(&categories)
    }

    #[test]
    fn all_keeps_provider_order_including_parent_chapters() {
        let tree = categories(&[
            ("a", None),
            ("one", Some("a")),
            ("b", None),
            ("two", Some("a")),
        ]);
        let chapters = ["one", "b", "two", "a", "one"];

        let group = |index| {
            chapters
                .into_iter()
                .filter(|id| tree.includes(index, Some(id)))
                .collect::<Vec<_>>()
        };

        assert_eq!(tree.roots, [0, 2]);
        assert_eq!(tree.parts(0).collect::<Vec<_>>(), [0, 1, 3]);
        assert_eq!(group(0), ["one", "two", "a", "one"]);
        assert_eq!(group(1), ["one", "one"]);
        assert_eq!(tree.root(3), 0);
        assert_eq!(tree.lineage(3).collect::<Vec<_>>(), [3, 0]);
    }

    #[test]
    fn stable_ids_restore_the_selected_part_before_falling_back_to_progress() {
        let tree = categories(&[("part", Some("a")), ("a", None), ("b", None)]);

        assert_eq!(tree.initial(Some("a"), Some("part"), Some("b")), Some(1));
        assert_eq!(tree.initial(None, Some("part"), Some("b")), Some(0));
        assert_eq!(tree.initial(None, Some("old"), Some("part")), Some(0));
        assert_eq!(tree.initial(None, None, None), Some(1));
    }

    #[test]
    fn flat_single_and_orphan_categories_stay_reachable() {
        for rows in [
            &[][..],
            &[("a", None)],
            &[("a", None), ("b", None), ("c", Some("missing"))],
        ] {
            let tree = categories(rows);

            assert_eq!(tree.roots.len(), rows.len());
            for index in tree.roots.iter().copied() {
                assert_eq!(tree.parts(index).collect::<Vec<_>>(), [index]);
            }
        }
    }
}
