use uuid::Uuid;

use crate::MusicItem;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

#[derive(Clone, Debug, Default)]
pub struct MusicQueue {
    tracks: Vec<MusicItem>,
    order: Vec<usize>,
    cursor: usize,
    shuffled: bool,
    repeat: RepeatMode,
}

impl MusicQueue {
    pub fn start(&mut self, tracks: Vec<MusicItem>, index: Option<usize>, shuffle: bool) {
        self.tracks = tracks;
        self.order = (0..self.tracks.len()).collect();
        self.cursor = index
            .unwrap_or_default()
            .min(self.tracks.len().saturating_sub(1));
        self.shuffled = false;

        if shuffle {
            if index.is_some() {
                self.set_shuffle(true);
            } else {
                self.order.sort_by_cached_key(|_| Uuid::new_v4());
                self.shuffled = true;
            }
        }
    }

    pub fn items(&self) -> impl ExactSizeIterator<Item = &MusicItem> {
        self.order.iter().map(|index| &self.tracks[*index])
    }

    pub fn item(&self, index: usize) -> Option<&MusicItem> {
        self.order.get(index).map(|track| &self.tracks[*track])
    }

    pub fn current_index(&self) -> Option<usize> {
        (!self.order.is_empty()).then_some(self.cursor)
    }

    pub fn current(&self) -> Option<&MusicItem> {
        self.item(self.cursor)
    }

    pub fn select(&mut self, index: usize) -> bool {
        if index >= self.order.len() {
            return false;
        }

        self.cursor = index;
        true
    }

    pub fn next_index(&self, manual: bool) -> Option<usize> {
        let cursor = self.current_index()?;

        if self.repeat == RepeatMode::One && !manual {
            Some(cursor)
        } else if cursor + 1 < self.order.len() {
            Some(cursor + 1)
        } else {
            (self.repeat == RepeatMode::All).then_some(0)
        }
    }

    pub fn previous_index(&self) -> Option<usize> {
        self.current_index()?
            .checked_sub(1)
            .or_else(|| (self.repeat == RepeatMode::All).then(|| self.order.len() - 1))
    }

    pub fn play_next(&mut self, tracks: Vec<MusicItem>) {
        let offset = self.current_index().map_or(0, |index| index + 1);
        let canonical = self
            .current_index()
            .map_or(0, |index| self.order[index] + 1);
        let count = tracks.len();

        self.tracks.splice(canonical..canonical, tracks);

        for index in &mut self.order {
            if *index >= canonical {
                *index += count;
            }
        }

        self.order
            .splice(offset..offset, canonical..canonical + count);
    }

    pub fn add_to_queue(&mut self, tracks: Vec<MusicItem>) {
        let first = self.tracks.len();

        self.tracks.extend(tracks);
        self.order.extend(first..self.tracks.len());
    }

    pub fn shuffled(&self) -> bool {
        self.shuffled
    }

    pub fn set_shuffle(&mut self, shuffled: bool) {
        let Some(current) = self.current_index() else {
            return;
        };

        if self.shuffled == shuffled {
            return;
        }

        self.shuffled = shuffled;

        if shuffled {
            self.order.swap(0, current);
            self.order[1..].sort_by_cached_key(|_| Uuid::new_v4());
            self.cursor = 0;
        } else {
            self.cursor = self.order[current];
            self.order.sort_unstable();
        }
    }

    pub fn repeat(&self) -> RepeatMode {
        self.repeat
    }

    pub fn set_repeat(&mut self, repeat: RepeatMode) {
        self.repeat = repeat;
    }
}

#[cfg(test)]
mod tests {
    use super::{MusicQueue, RepeatMode};
    use crate::{MusicItem, MusicKind, ServerId, ServerItemId, TitleKey};

    fn track(title: &str) -> MusicItem {
        MusicItem {
            key: TitleKey::Server {
                server: ServerId::new("fixture"),
                item: ServerItemId::new(title),
            },
            kind: MusicKind::Track,
            title: title.into(),
            artist: None,
            album: None,
            artwork: Default::default(),
            year: None,
            disc: None,
            track: None,
            duration: None,
        }
    }

    fn titles(queue: &MusicQueue) -> Vec<&str> {
        queue.items().map(|track| track.title.as_str()).collect()
    }

    #[test]
    fn play_next_preserves_album_order_and_add_appends_even_with_duplicates() {
        let mut queue = MusicQueue::default();

        queue.start(vec![track("A"), track("B")], Some(0), false);
        queue.play_next(vec![track("C"), track("D")]);
        queue.add_to_queue(vec![track("A")]);

        assert_eq!(titles(&queue), ["A", "C", "D", "B", "A"]);
        assert_eq!(queue.next_index(false), Some(1));
        assert_eq!(queue.previous_index(), None);
        assert!(queue.select(4));
        assert_eq!(queue.next_index(true), None);
        assert!(!queue.select(5));
        assert_eq!(queue.previous_index(), Some(3));
    }

    #[test]
    fn shuffle_keeps_current_and_restores_canonical_play_next_order() {
        let mut queue = MusicQueue::default();

        queue.start(vec![track("A"), track("B"), track("C")], Some(1), true);
        queue.play_next(vec![track("D")]);
        queue.add_to_queue(vec![track("E")]);

        assert!(queue.shuffled());
        assert_eq!(&titles(&queue)[..2], ["B", "D"]);
        assert_eq!(titles(&queue).last(), Some(&"E"));

        queue.set_shuffle(false);

        assert!(!queue.shuffled());
        assert_eq!(queue.current_index(), Some(1));
        assert_eq!(titles(&queue), ["A", "B", "D", "C", "E"]);
    }

    #[test]
    fn repeat_one_is_natural_only_and_repeat_all_wraps_in_both_directions() {
        let mut queue = MusicQueue::default();

        queue.set_repeat(RepeatMode::All);

        assert_eq!(queue.next_index(false), None);
        assert_eq!(queue.previous_index(), None);

        queue.play_next(vec![track("A"), track("B")]);
        queue.set_repeat(RepeatMode::One);

        assert_eq!(queue.next_index(false), Some(0));
        assert_eq!(queue.next_index(true), Some(1));
        assert_eq!(queue.previous_index(), None);

        queue.set_repeat(RepeatMode::All);

        assert_eq!(queue.previous_index(), Some(1));
        assert!(queue.select(1));
        assert_eq!(queue.next_index(false), Some(0));
    }
}
