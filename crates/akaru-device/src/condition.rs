use std::time::Duration;

const LONGER_PAUSES: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Condition {
    pub shown: bool,
    pub small_window: bool,
    pub away: bool,
    pub visit: u64,
    pub saving_power: bool,
    pub hot: bool,
    pub cut_off: bool,
    pub metered: bool,
    pub low_data: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preloading {
    Nothing,
    NextOnly,
    Freely,
}

impl Default for Condition {
    fn default() -> Self {
        Self {
            shown: true,
            small_window: false,
            away: false,
            visit: 0,
            saving_power: false,
            hot: false,
            cut_off: false,
            metered: false,
            low_data: false,
        }
    }
}

impl Condition {
    pub fn is_watched(self) -> bool {
        self.shown || self.small_window
    }

    pub fn spares_power(self) -> bool {
        self.saving_power || self.hot
    }

    pub fn spares_data(self) -> bool {
        self.metered || self.low_data
    }

    pub fn decorates(self) -> bool {
        self.shown && !self.spares_power()
    }

    pub fn preloading(self) -> Preloading {
        if !self.is_watched() || self.spares_data() {
            Preloading::Nothing
        } else if self.spares_power() {
            Preloading::NextOnly
        } else {
            Preloading::Freely
        }
    }

    pub fn shares_torrents(self) -> bool {
        self.is_watched() && !self.spares_power() && !self.spares_data()
    }

    pub fn downloads_unasked(self) -> bool {
        !self.spares_data()
    }

    pub fn prefers_small_streams(self) -> bool {
        self.spares_data()
    }

    pub fn pause_between_refreshes(self, usual: Duration) -> Duration {
        if self.spares_power() {
            usual * LONGER_PAUSES
        } else {
            usual
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Condition, Preloading};

    const ALL: [bool; 2] = [false, true];

    fn every_condition() -> impl Iterator<Item = Condition> {
        ALL.into_iter().flat_map(|shown| {
            ALL.into_iter().flat_map(move |saving_power| {
                ALL.into_iter().flat_map(move |hot| {
                    ALL.into_iter().flat_map(move |metered| {
                        ALL.into_iter().map(move |low_data| Condition {
                            shown,
                            saving_power,
                            hot,
                            metered,
                            low_data,
                            ..Condition::default()
                        })
                    })
                })
            })
        })
    }

    #[test]
    fn nothing_special_allows_everything() {
        let usual = Condition::default();
        let minute = Duration::from_secs(60);

        assert!(usual.decorates());
        assert!(usual.shares_torrents());
        assert!(usual.downloads_unasked());
        assert!(!usual.prefers_small_streams());
        assert_eq!(usual.preloading(), Preloading::Freely);
        assert_eq!(usual.pause_between_refreshes(minute), minute);
    }

    #[test]
    fn a_warm_device_is_spared_like_one_that_saves_power() {
        let saving = Condition {
            saving_power: true,
            ..Condition::default()
        };
        let hot = Condition {
            hot: true,
            ..Condition::default()
        };
        let minute = Duration::from_secs(60);

        for condition in [saving, hot] {
            assert!(!condition.decorates());
            assert!(!condition.shares_torrents());
            assert!(condition.downloads_unasked());
            assert_eq!(condition.preloading(), Preloading::NextOnly);
            assert_eq!(condition.pause_between_refreshes(minute), minute * 4);
        }
    }

    #[test]
    fn mobile_data_is_only_for_what_somebody_asked() {
        let metered = Condition {
            metered: true,
            ..Condition::default()
        };
        let low_data = Condition {
            low_data: true,
            ..Condition::default()
        };

        for condition in [metered, low_data] {
            assert!(condition.decorates());
            assert!(!condition.shares_torrents());
            assert!(!condition.downloads_unasked());
            assert!(condition.prefers_small_streams());
            assert_eq!(condition.preloading(), Preloading::Nothing);
        }
    }

    #[test]
    fn a_film_in_the_small_window_keeps_what_it_needs_while_the_interface_rests() {
        let watching = Condition {
            shown: false,
            small_window: true,
            ..Condition::default()
        };

        assert!(watching.is_watched());
        assert!(!watching.decorates());
        assert!(watching.shares_torrents());
        assert_eq!(watching.preloading(), Preloading::Freely);
    }

    #[test]
    fn nothing_decorates_preloads_or_shares_after_leaving() {
        for condition in every_condition().filter(|condition| !condition.shown) {
            assert!(!condition.decorates());
            assert!(!condition.shares_torrents());
            assert_eq!(condition.preloading(), Preloading::Nothing);
        }
    }
}
