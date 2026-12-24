use crate::Picture;

const BLACK: u8 = 26;
const LIT: u8 = 40;
const LIT_SHARE: f32 = 0.4;
const THINNEST: f32 = 0.01;
const THICKEST: f32 = 0.26;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub left: usize,
    pub top: usize,
    pub width: usize,
    pub height: usize,
}

#[derive(Clone, Copy)]
enum Line {
    Row(usize),
    Column(usize),
}

impl Picture<'_> {
    pub fn without_bars(&self) -> Option<Part> {
        let whole = Part {
            left: 0,
            top: 0,
            width: self.width,
            height: self.height,
        };

        let rows = self.bar(whole, whole.height, Line::Row);
        let middle = Part {
            top: rows,
            height: whole.height - 2 * rows,
            ..whole
        };
        let columns = self.bar(middle, middle.width, Line::Column);

        (rows + columns > 0).then_some(Part {
            left: columns,
            width: middle.width - 2 * columns,
            ..middle
        })
    }

    fn bar(&self, part: Part, lines: usize, line: impl Fn(usize) -> Line) -> usize {
        let thickest = (lines as f32 * THICKEST) as usize;
        let black = |index: &usize| {
            self.cells(part, line(*index))
                .all(|[red, green, blue, alpha]| {
                    alpha == u8::MAX && red.max(green).max(blue) <= BLACK
                })
        };

        let before = (0..lines).take(thickest + 1).take_while(black).count();
        let after = (0..lines)
            .rev()
            .take(thickest + 1)
            .take_while(black)
            .count();

        let bar = before.min(after);
        let softened = bar + 1 + lines / 540;

        let edge = if before <= after {
            softened
        } else {
            lines.saturating_sub(softened + 1)
        };
        let real = bar <= thickest
            && bar as f32 >= (lines as f32 * THINNEST).max(2.0)
            && self.lit(part, line(edge)) >= LIT_SHARE;

        if real { softened } else { 0 }
    }

    fn lit(&self, part: Part, line: Line) -> f32 {
        let (lit, all) =
            self.cells(part, line)
                .fold((0, 0), |(lit, all), [red, green, blue, _]| {
                    (lit + u32::from(red.max(green).max(blue) >= LIT), all + 1)
                });

        lit as f32 / all.max(1) as f32
    }

    fn cells(&self, part: Part, line: Line) -> impl Iterator<Item = [u8; 4]> {
        let (start, step, count) = match line {
            Line::Row(row) => ((part.top + row) * self.width + part.left, 1, part.width),
            Line::Column(column) => (
                part.top * self.width + part.left + column,
                self.width,
                part.height,
            ),
        };

        self.pixels[start..]
            .iter()
            .step_by(step)
            .take(count)
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::Part;
    use crate::Picture;

    const SCENE: [u8; 4] = [120, 90, 70, 255];
    const NEARLY_BLACK: [u8; 4] = [16, 17, 16, 255];

    fn painted((width, height): (usize, usize), cell: impl Fn(usize, usize) -> [u8; 4]) -> Vec<u8> {
        (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| cell(x, y))
            .collect()
    }

    fn part(size: (usize, usize), cell: impl Fn(usize, usize) -> [u8; 4]) -> Option<Part> {
        let bytes = painted(size, cell);

        Picture::new(size.0 as u32, size.1 as u32, &bytes)
            .unwrap()
            .without_bars()
    }

    #[test]
    fn a_wide_film_loses_the_bars_above_and_below() {
        let film = part((960, 540), |_, y| {
            if (70..470).contains(&y) {
                SCENE
            } else {
                NEARLY_BLACK
            }
        });

        assert_eq!(
            film,
            Some(Part {
                left: 0,
                top: 72,
                width: 960,
                height: 396,
            })
        );
    }

    #[test]
    fn an_old_programme_loses_the_bars_at_its_sides() {
        let programme = part((320, 180), |x, _| {
            if (40..280).contains(&x) {
                SCENE
            } else {
                NEARLY_BLACK
            }
        });

        assert_eq!(
            programme,
            Some(Part {
                left: 41,
                top: 0,
                width: 238,
                height: 180,
            })
        );
    }

    #[test]
    fn a_frame_on_all_four_sides_goes_too() {
        let framed = part((400, 300), |x, y| {
            if (50..350).contains(&x) && (40..260).contains(&y) {
                SCENE
            } else {
                NEARLY_BLACK
            }
        });

        assert_eq!(
            framed,
            Some(Part {
                left: 51,
                top: 41,
                width: 298,
                height: 218,
            })
        );
    }

    #[test]
    fn a_dark_side_of_the_scene_does_not_hide_the_bar_beside_it() {
        let night = part((960, 540), |_, y| {
            if (170..470).contains(&y) {
                SCENE
            } else {
                NEARLY_BLACK
            }
        });

        assert_eq!(
            night,
            Some(Part {
                left: 0,
                top: 72,
                width: 960,
                height: 396,
            })
        );
    }

    #[test]
    fn a_picture_without_bars_stays_whole() {
        let bright = part((320, 180), |_, _| SCENE);
        let black = part((320, 180), |_, _| NEARLY_BLACK);
        let tiny = part((1, 1), |_, _| NEARLY_BLACK);
        let thin = part((320, 180), |_, y| {
            if (1..179).contains(&y) {
                SCENE
            } else {
                NEARLY_BLACK
            }
        });
        let one_sided = part((320, 180), |_, y| if y > 30 { SCENE } else { NEARLY_BLACK });
        let figure = part((320, 180), |x, y| {
            if (130..190).contains(&x) && (30..150).contains(&y) {
                SCENE
            } else {
                NEARLY_BLACK
            }
        });
        let fading = part((320, 180), |_, y| {
            let light = 16 + y.min(179 - y) as u8 / 2;

            [light, light, light, 255]
        });
        let upright = part((320, 180), |x, _| {
            if (110..210).contains(&x) {
                SCENE
            } else {
                NEARLY_BLACK
            }
        });
        let cut_out = part((320, 180), |x, _| {
            if (40..280).contains(&x) {
                SCENE
            } else {
                [0; 4]
            }
        });

        for whole in [
            bright, black, tiny, thin, one_sided, figure, fading, upright, cut_out,
        ] {
            assert_eq!(whole, None);
        }
    }
}
