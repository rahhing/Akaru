use std::collections::BTreeMap;

use crate::live_tv::{ChannelEntry, ChannelKey, DvrEntry, GuideRange, TvFailure, TvProgramme};

const HALF_HOUR: f64 = 1_800.0;

#[derive(Default)]
struct ChannelSchedule {
    programmes: Vec<DvrEntry<TvProgramme>>,
    latest_ends: Vec<i64>,
}

pub struct Guide {
    pub range: GuideRange,
    pub channels: Vec<ChannelEntry>,
    pub failures: Vec<TvFailure>,
    schedules: Vec<ChannelSchedule>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuideViewport {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub row_height: f64,
    pub half_hour_width: f64,
}

pub struct GuideWindow<'a> {
    pub channels: std::ops::Range<usize>,
    pub time: GuideRange,
    pub cells: Vec<GuideCell<'a>>,
    pub now_line: Option<f64>,
}

pub struct GuideCell<'a> {
    pub programme: &'a DvrEntry<TvProgramme>,
    pub row: usize,
    pub x: f64,
    pub width: f64,
}

pub struct NowNext<'a> {
    pub current: Option<&'a DvrEntry<TvProgramme>>,
    pub next: Option<&'a DvrEntry<TvProgramme>>,
}

impl Guide {
    pub fn new(
        range: GuideRange,
        channels: Vec<ChannelEntry>,
        programmes: Vec<DvrEntry<TvProgramme>>,
        failures: Vec<TvFailure>,
    ) -> Self {
        let indexes: BTreeMap<_, _> = channels
            .iter()
            .enumerate()
            .map(|(index, entry)| (entry.key.clone(), index))
            .collect();
        let mut schedules: Vec<_> = (0..channels.len())
            .map(|_| ChannelSchedule::default())
            .collect();

        for programme in programmes {
            let key = ChannelKey {
                server: programme.server.clone(),
                channel: programme.value.channel.clone(),
            };
            let airtime = programme.value.airtime;

            if airtime.start < airtime.end
                && range.overlaps(airtime)
                && let Some(&row) = indexes.get(&key)
            {
                schedules[row].programmes.push(programme);
            }
        }

        for schedule in &mut schedules {
            schedule
                .programmes
                .sort_by_key(|row| row.value.airtime.start);

            let mut end = i64::MIN;

            for programme in &schedule.programmes {
                end = end.max(programme.value.airtime.end);
                schedule.latest_ends.push(end);
            }
        }

        Self {
            range,
            channels,
            failures,
            schedules,
        }
    }

    pub fn now_next(&self, row: usize, now: i64) -> NowNext<'_> {
        let Some(schedule) = self.schedules.get(row) else {
            return NowNext {
                current: None,
                next: None,
            };
        };
        let start = schedule.latest_ends.partition_point(|end| *end <= now);
        let boundary = schedule
            .programmes
            .partition_point(|row| row.value.airtime.start <= now);

        let current = schedule.programmes[start..boundary]
            .iter()
            .rev()
            .find(|row| row.value.airtime.contains(now));
        let next = schedule.programmes.get(boundary);

        NowNext { current, next }
    }

    pub fn window(&self, viewport: GuideViewport, now: i64) -> GuideWindow<'_> {
        let GuideViewport {
            x,
            y,
            width,
            height,
            row_height,
            half_hour_width,
        } = viewport;
        let y = y.max(0.0);
        let x = x.max(0.0);
        let scale = half_hour_width / HALF_HOUR;

        let first = ((y / row_height).floor() as usize).min(self.channels.len());
        let last = (((y + height.max(0.0)) / row_height).ceil() as usize).min(self.channels.len());
        let time_at = |offset: f64| {
            self.range
                .start
                .saturating_add(offset as i64)
                .min(self.range.end)
        };
        let time = GuideRange {
            start: time_at((x / scale).floor()),
            end: time_at(((x + width.max(0.0)) / scale).ceil()),
        };
        let pixel = |timestamp: i64| timestamp.saturating_sub(self.range.start) as f64 * scale - x;
        let now_x = pixel(now);
        let now_line = (self.range.contains(now) && (0.0..width).contains(&now_x)).then_some(now_x);
        let mut cells = Vec::new();

        if width > 0.0 && height > 0.0 && time.start < time.end {
            for (row, schedule) in self.schedules.iter().enumerate().take(last).skip(first) {
                let begin = schedule
                    .latest_ends
                    .partition_point(|end| *end <= time.start);
                let end = schedule
                    .programmes
                    .partition_point(|row| row.value.airtime.start < time.end);

                for programme in &schedule.programmes[begin..end] {
                    let airtime = programme.value.airtime;
                    let left = pixel(airtime.start).max(0.0);
                    let right = pixel(airtime.end).min(width);

                    if right > left {
                        cells.push(GuideCell {
                            programme,
                            row,
                            x: left,
                            width: right - left,
                        });
                    }
                }
            }
        }

        GuideWindow {
            channels: first..last,
            time,
            cells,
            now_line,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Guide, GuideViewport};
    use crate::{
        ServerId, ServerItemId,
        live_tv::{ChannelEntry, ChannelKey, DvrEntry, GuideRange, TvChannel, TvProgramme},
    };

    fn fixture(channels: usize, slots: usize) -> Guide {
        let server = ServerId::new("mock");
        let mut lineup = Vec::new();
        let mut airings = Vec::new();

        for row in 0..channels {
            let channel = ServerItemId::new(row.to_string());

            lineup.push(ChannelEntry {
                key: ChannelKey {
                    server: server.clone(),
                    channel: channel.clone(),
                },
                channel: TvChannel {
                    id: channel.clone(),
                    identifier: None,
                    name: "News".into(),
                    number: None,
                    logo: None,
                },
                favourite: false,
            });

            for slot in 0..slots {
                let start = slot as i64 * 1_800;
                let end = start + 1_800;

                airings.push(DvrEntry {
                    server: server.clone(),
                    value: TvProgramme {
                        id: ServerItemId::new(slot.to_string()),
                        channel: channel.clone(),
                        title: format!("Programme {slot}"),
                        series: None,
                        summary: None,
                        airtime: GuideRange { start, end },
                        can_record_series: false,
                    },
                });
            }
        }

        Guide::new(
            GuideRange {
                start: 0,
                end: slots as i64 * 1_800,
            },
            lineup,
            airings,
            Vec::new(),
        )
    }

    #[test]
    fn now_and_next_follow_airing_boundaries() {
        let guide = fixture(2, 4);
        let now = guide.now_next(1, 1_800);
        let before = guide.now_next(0, -1);
        let after = guide.now_next(0, 7_200);

        assert_eq!(now.current.unwrap().value.id.as_str(), "1");
        assert_eq!(now.next.unwrap().value.id.as_str(), "2");
        assert!(before.current.is_none());
        assert_eq!(before.next.unwrap().value.id.as_str(), "0");
        assert!(after.current.is_none() && after.next.is_none());
    }

    #[test]
    fn window_materializes_only_onscreen_rows_and_airings() {
        let guide = fixture(350, 336);
        let window = guide.window(
            GuideViewport {
                x: 240.0 * 200.0 + 60.0,
                y: 54.0 * 200.0 + 20.0,
                width: 320.0,
                height: 131.0,
                row_height: 54.0,
                half_hour_width: 240.0,
            },
            1_800 * 201,
        );
        let first = &window.cells[0];
        let last = window.cells.last().unwrap();

        assert_eq!(window.channels, 200..203);
        assert_eq!(window.cells.len(), 6);
        assert_eq!(window.now_line, Some(180.0));
        assert_eq!((first.row, first.x, first.width), (200, 0.0, 180.0));
        assert_eq!((last.row, last.x, last.width), (202, 180.0, 140.0));
    }

    #[test]
    fn offscreen_and_boundary_cells_are_excluded() {
        let guide = fixture(2, 4);
        let window = guide.window(
            GuideViewport {
                x: 240.0,
                y: 54.0,
                width: 240.0,
                height: 54.0,
                row_height: 54.0,
                half_hour_width: 240.0,
            },
            3_600,
        );

        assert_eq!(window.channels, 1..2);
        assert_eq!(window.cells.len(), 1);
        assert_eq!(window.cells[0].programme.value.id.as_str(), "1");
        assert_eq!(window.now_line, None);
    }
}
