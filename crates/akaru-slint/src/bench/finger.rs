use std::{str::FromStr, time::Duration};

use i_slint_core::{
    animations::Instant,
    input::{TouchHistory, TouchPhase},
    lengths::LogicalPoint,
    platform::{InternalEvent, WindowEvent},
};
use slint::LogicalSize;

const FLICK: Duration = Duration::from_millis(130);
const COAST: Duration = Duration::from_millis(640);
const TAP: Duration = Duration::from_millis(60);
const HOLD: Duration = Duration::from_millis(900);
const PULL: Duration = Duration::from_millis(500);
const DRAG: Duration = Duration::from_millis(700);
const STAND: Duration = Duration::from_millis(300);
const REST: Duration = Duration::from_millis(500);

const LOW: Spot = Spot { x: 0.5, y: 0.72 };
const HIGH: Spot = Spot { x: 0.5, y: 0.24 };
const NEAR_THE_TOP: Spot = Spot { x: 0.5, y: 0.3 };
const PULLED_DOWN: Spot = Spot { x: 0.5, y: 0.55 };
const LEFT: f32 = 0.15;
const RIGHT: f32 = 0.85;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum FingerError {
    #[error("the finger has nothing to do")]
    Nothing,
    #[error(
        "{0} is not a move of a finger; use up, down, left@Y, right@Y, drag@FROM,TO, tap@X,Y, hold@X,Y, pull or rest"
    )]
    Unknown(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    x: f32,
    y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Move {
    path: Option<(Spot, Spot)>,
    touches: Duration,
    stands: Duration,
    leaves: Duration,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finger(Vec<Move>);

#[derive(Clone, Copy)]
pub struct Step {
    touch: Option<(LogicalPoint, TouchPhase)>,
    pub lasts: Duration,
}

impl Spot {
    fn towards(self, end: Self, share: f32) -> Self {
        Self {
            x: self.x + (end.x - self.x) * share,
            y: self.y + (end.y - self.y) * share,
        }
    }

    fn within(self, size: LogicalSize) -> LogicalPoint {
        LogicalPoint::new(self.x * size.width, self.y * size.height)
    }
}

impl Move {
    const fn flick(from: Spot, to: Spot) -> Self {
        Self {
            path: Some((from, to)),
            touches: FLICK,
            stands: Duration::ZERO,
            leaves: COAST,
        }
    }

    const fn press(at: Spot, touches: Duration) -> Self {
        Self {
            path: Some((at, at)),
            touches,
            stands: Duration::ZERO,
            leaves: COAST,
        }
    }

    fn parse(word: &str) -> Option<Self> {
        let (name, place) = match word.split_once('@') {
            Some((name, place)) => (name, Some(place)),
            None => (word, None),
        };
        let height = || place?.parse::<f32>().ok();
        let spot = || {
            let (x, y) = place?.split_once(',')?;

            Some(Spot {
                x: x.parse().ok()?,
                y: y.parse().ok()?,
            })
        };

        Some(match name {
            "up" => Self::flick(LOW, HIGH),
            "down" => Self::flick(HIGH, LOW),
            "left" => {
                let y = height()?;

                Self::flick(Spot { x: RIGHT, y }, Spot { x: LEFT, y })
            }
            "right" => {
                let y = height()?;

                Self::flick(Spot { x: LEFT, y }, Spot { x: RIGHT, y })
            }
            "drag" => {
                let Spot { x: from, y: to } = spot()?;

                Self {
                    path: Some((Spot { x: 0.5, y: from }, Spot { x: 0.5, y: to })),
                    touches: DRAG,
                    stands: STAND,
                    leaves: REST,
                }
            }
            "tap" => Self::press(spot()?, TAP),
            "hold" => Self::press(spot()?, HOLD),
            "pull" => Self {
                path: Some((NEAR_THE_TOP, PULLED_DOWN)),
                touches: PULL,
                stands: Duration::ZERO,
                leaves: COAST,
            },
            "rest" => Self {
                path: None,
                touches: Duration::ZERO,
                stands: Duration::ZERO,
                leaves: REST,
            },
            _ => return None,
        })
    }

    fn steps(self, size: LogicalSize, a_second: u32) -> Vec<Step> {
        let lasts = Duration::from_secs(1) / a_second;
        let Some((from, to)) = self.path else {
            return vec![Step {
                touch: None,
                lasts: self.leaves,
            }];
        };
        let count = steps_in(self.touches, lasts).max(1);
        let stands = steps_in(self.stands, lasts);

        let step = |index: u32, phase, lasts| Step {
            touch: Some((
                from.towards(to, index as f32 / count as f32).within(size),
                phase,
            )),
            lasts,
        };

        std::iter::once(step(0, TouchPhase::Started, lasts))
            .chain((1..=count).map(|index| step(index, TouchPhase::Moved, lasts)))
            .chain((0..stands).map(|_| step(count, TouchPhase::Moved, lasts)))
            .chain([step(count, TouchPhase::Ended, self.leaves)])
            .collect()
    }
}

fn steps_in(span: Duration, lasts: Duration) -> u32 {
    (span.as_secs_f32() / lasts.as_secs_f32()).round() as u32
}

impl Finger {
    pub fn steps(&self, size: LogicalSize, a_second: u32) -> Vec<Step> {
        self.0
            .iter()
            .flat_map(|movement| movement.steps(size, a_second))
            .collect()
    }
}

impl Default for Finger {
    fn default() -> Self {
        let there = Move::flick(LOW, HIGH);
        let back = Move::flick(HIGH, LOW);

        Self(vec![there, there, there, there, back, back, back, back])
    }
}

impl FromStr for Finger {
    type Err = FingerError;

    fn from_str(text: &str) -> Result<Self, FingerError> {
        let moves = text
            .split_whitespace()
            .map(|word| Move::parse(word).ok_or_else(|| FingerError::Unknown(word.to_owned())))
            .collect::<Result<Vec<_>, _>>()?;

        if moves.is_empty() {
            return Err(FingerError::Nothing);
        }

        Ok(Self(moves))
    }
}

impl Step {
    pub fn event(&self, now: Instant) -> Option<WindowEvent> {
        let (position, phase) = self.touch?;

        Some(WindowEvent::internal(InternalEvent::Touch {
            id: 0,
            position,
            phase,
            event_time: Some(now),
            history: TouchHistory::default(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: LogicalSize = LogicalSize {
        width: 400.0,
        height: 800.0,
    };

    fn phases(steps: &[Step]) -> Vec<TouchPhase> {
        steps
            .iter()
            .filter_map(|step| step.touch.map(|(_, phase)| phase))
            .collect()
    }

    #[test]
    fn a_flick_touches_moves_and_lets_go() -> Result<(), FingerError> {
        let steps = "up".parse::<Finger>()?.steps(PHONE, 60);
        let phases = phases(&steps);

        assert_eq!(phases.first(), Some(&TouchPhase::Started));
        assert_eq!(phases.last(), Some(&TouchPhase::Ended));
        assert_eq!(steps.last().map(|step| step.lasts), Some(COAST));
        Ok(())
    }

    #[test]
    fn a_faster_screen_gets_smaller_steps_of_the_same_length() -> Result<(), FingerError> {
        let finger = "up".parse::<Finger>()?;
        let slow = finger.steps(PHONE, 60);
        let fast = finger.steps(PHONE, 120);

        let end = |steps: &[Step]| steps.last().and_then(|step| step.touch).map(|(at, _)| at);

        assert_eq!((slow.len(), fast.len()), (10, 18));
        assert_eq!(end(&slow), end(&fast));
        Ok(())
    }

    #[test]
    fn a_press_stays_where_it_is() -> Result<(), FingerError> {
        let steps = "hold@0.5,0.25".parse::<Finger>()?.steps(PHONE, 60);

        assert!(
            steps
                .iter()
                .filter_map(|step| step.touch)
                .all(|(at, _)| at == LogicalPoint::new(200.0, 200.0))
        );
        Ok(())
    }

    #[test]
    fn a_drag_stands_still_before_it_lets_go() -> Result<(), FingerError> {
        let steps = "drag@0.75,0.25".parse::<Finger>()?.steps(PHONE, 60);
        let places = steps
            .iter()
            .filter_map(|step| step.touch.map(|(at, _)| at))
            .collect::<Vec<_>>();
        let (moving, still) = places.split_at(places.len() - 19);

        assert_eq!(places.first(), Some(&LogicalPoint::new(200.0, 600.0)));
        assert!(
            still
                .iter()
                .all(|at| *at == LogicalPoint::new(200.0, 200.0))
        );
        assert_ne!(moving.get(moving.len() - 2), moving.last());
        Ok(())
    }

    #[test]
    fn words_a_finger_does_not_know_are_refused() {
        assert_eq!("".parse::<Finger>(), Err(FingerError::Nothing));
        for word in ["wave", "tap", "tap@1", "left", "drag@1"] {
            assert_eq!(
                word.parse::<Finger>(),
                Err(FingerError::Unknown(word.to_owned()))
            );
        }
    }
}
