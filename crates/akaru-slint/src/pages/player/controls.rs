use crate::PlayerStyle;

pub(super) const BACK: i32 = 0;
pub(super) const PLAY: i32 = 1;
pub(super) const PREVIOUS: i32 = 2;
pub(super) const NEXT: i32 = 3;
pub(super) const VOLUME: i32 = 4;
pub(super) const SUBTITLES: i32 = 5;
pub(super) const AUDIO: i32 = 6;
pub(super) const FULLSCREEN: i32 = 7;
pub(super) const SETTINGS: i32 = 8;
pub(super) const SKIP_MARKER: i32 = 9;
pub(super) const PLAY_NEXT: i32 = 10;
pub(super) const CANCEL_NEXT: i32 = 11;
pub(super) const PICTURE_IN_PICTURE: i32 = 12;
pub(super) const JUMP_BACK: i32 = 13;
pub(super) const JUMP_FORWARD: i32 = 14;
pub(super) const EPISODES: i32 = 15;

const ISLANDS: &[i32] = &[
    BACK,
    JUMP_BACK,
    PREVIOUS,
    PLAY,
    JUMP_FORWARD,
    NEXT,
    VOLUME,
    SUBTITLES,
    EPISODES,
    SETTINGS,
    PICTURE_IN_PICTURE,
    FULLSCREEN,
];
const FLOATING: &[i32] = &[
    BACK,
    VOLUME,
    PREVIOUS,
    JUMP_BACK,
    PLAY,
    JUMP_FORWARD,
    NEXT,
    EPISODES,
    SUBTITLES,
    SETTINGS,
    PICTURE_IN_PICTURE,
    FULLSCREEN,
];
const BIG_TYPE: &[i32] = &[
    BACK,
    PREVIOUS,
    PLAY,
    JUMP_BACK,
    JUMP_FORWARD,
    NEXT,
    VOLUME,
    EPISODES,
    SUBTITLES,
    AUDIO,
    SETTINGS,
    PICTURE_IN_PICTURE,
    FULLSCREEN,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Shown {
    pub back: bool,
    pub live: bool,
    pub jumps: bool,
    pub episodes: bool,
    pub tight: bool,
    pub small_window: bool,
    pub skip: bool,
    pub up_next: bool,
    pub in_sheet: bool,
    pub compact: bool,
}

pub(super) fn keys(style: PlayerStyle, shown: Shown) -> Vec<i32> {
    if shown.compact {
        let mut keys = vec![BACK, PLAY, PICTURE_IN_PICTURE];

        if shown.up_next {
            keys.extend([PLAY_NEXT, CANCEL_NEXT]);
        } else if shown.skip {
            keys.push(SKIP_MARKER);
        }

        return keys;
    }

    let order = match style {
        PlayerStyle::Islands => ISLANDS,
        PlayerStyle::Floating => FLOATING,
        PlayerStyle::BigType => BIG_TYPE,
    };

    let mut keys: Vec<i32> = order
        .iter()
        .copied()
        .filter(|key| match *key {
            PREVIOUS => match style {
                PlayerStyle::Islands | PlayerStyle::Floating => shown.back,
                PlayerStyle::BigType => shown.back && shown.live,
            },
            JUMP_BACK | JUMP_FORWARD => shown.jumps && !shown.tight,
            PICTURE_IN_PICTURE => shown.small_window,
            EPISODES => shown.episodes,
            BACK | NEXT => !shown.in_sheet,
            _ => true,
        })
        .collect();

    if shown.skip {
        keys.push(SKIP_MARKER);
    }
    if shown.up_next {
        keys.extend([PLAY_NEXT, CANCEL_NEXT]);
    }

    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPISODE: Shown = Shown {
        back: true,
        live: false,
        jumps: true,
        episodes: true,
        tight: false,
        small_window: true,
        skip: false,
        up_next: false,
        in_sheet: false,
        compact: false,
    };

    #[test]
    fn each_style_walks_its_buttons_from_left_to_right() {
        assert_eq!(
            keys(PlayerStyle::Islands, EPISODE),
            [0, 13, 2, 1, 14, 3, 4, 5, 15, 8, 12, 7]
        );
        assert_eq!(
            keys(PlayerStyle::Floating, EPISODE),
            [0, 4, 2, 13, 1, 14, 3, 15, 5, 8, 12, 7]
        );
        assert_eq!(
            keys(PlayerStyle::BigType, EPISODE),
            [0, 1, 13, 14, 3, 4, 15, 5, 6, 8, 12, 7]
        );
    }

    #[test]
    fn live_television_steps_channels_beside_play_and_never_jumps() {
        let live = Shown {
            live: true,
            jumps: false,
            episodes: false,
            ..EPISODE
        };

        for style in [
            PlayerStyle::Islands,
            PlayerStyle::Floating,
            PlayerStyle::BigType,
        ] {
            let keys = keys(style, live);
            let play = keys.iter().position(|key| *key == PLAY).unwrap();

            assert_eq!(keys[play - 1], PREVIOUS);
            assert_eq!(keys[play + 1], NEXT);
            assert!(!keys.contains(&JUMP_BACK));
            assert!(!keys.contains(&EPISODES));
        }
    }

    #[test]
    fn a_tight_window_keeps_everything_but_the_jumps_and_the_small_window() {
        let tight = Shown {
            tight: true,
            small_window: false,
            skip: true,
            up_next: true,
            ..EPISODE
        };

        assert_eq!(
            keys(PlayerStyle::Islands, tight),
            [0, 2, 1, 3, 4, 5, 15, 8, 7, 9, 10, 11]
        );
    }

    #[test]
    fn a_trailer_in_its_sheet_offers_no_way_back_or_on() {
        let trailer = Shown {
            back: false,
            episodes: false,
            in_sheet: true,
            ..EPISODE
        };

        assert_eq!(
            keys(PlayerStyle::Islands, trailer),
            [13, 1, 14, 4, 5, 8, 12, 7]
        );
    }
}
