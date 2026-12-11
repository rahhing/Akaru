use std::time::Duration;

pub const TARGET_FRAMES: u32 = 600;
pub const MIN_INTERVAL: Duration = Duration::from_secs(2);
pub const MAX_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    interval: Duration,
    slots: u32,
}

impl Plan {
    pub fn new(duration: Duration, floor: Duration) -> Self {
        let interval = (duration / TARGET_FRAMES)
            .clamp(MIN_INTERVAL, MAX_INTERVAL)
            .max(floor);
        let slots = duration
            .as_millis()
            .div_ceil(interval.as_millis())
            .clamp(1, u128::from(u32::MAX));

        Self {
            interval,
            slots: slots as u32,
        }
    }

    pub fn interval(&self) -> Duration {
        self.interval
    }

    pub fn slots(&self) -> u32 {
        self.slots
    }

    pub fn target(&self, slot: u32) -> Duration {
        self.interval * slot + self.interval / 2
    }

    pub fn slot_of(&self, at: Duration) -> u32 {
        let slot = at.as_millis() / self.interval.as_millis();

        u32::try_from(slot).unwrap_or(u32::MAX).min(self.slots - 1)
    }

    pub fn sweep_len(&self) -> u32 {
        self.slots.next_power_of_two()
    }

    pub fn sweep_slot(&self, position: u32) -> Option<u32> {
        let bits = self.sweep_len().trailing_zeros();
        let slot = if bits == 0 {
            0
        } else {
            position.reverse_bits() >> (u32::BITS - bits)
        };

        (position < self.sweep_len() && slot < self.slots).then_some(slot)
    }
}
