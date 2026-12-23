#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Sampling {
    pub temperature: f32,
    pub top_k: u32,
    pub top_p: f32,
    pub penalty: f32,
}

impl Sampling {
    pub const GREEDY: Self = Self {
        temperature: 1.0,
        top_k: 1,
        top_p: 1.0,
        penalty: 1.0,
    };
}

#[derive(Clone, Copy)]
pub(super) struct Place {
    pub seed: u32,
    pub frame: u32,
    pub book: u32,
}

fn scramble(value: u32) -> u32 {
    let mixed = value.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let word = ((mixed >> ((mixed >> 28) + 4)) ^ mixed).wrapping_mul(277_803_737);

    (word >> 22) ^ word
}

fn noise(place: Place, candidate: u32) -> f32 {
    let position = place.frame * 16 + place.book;
    let hash = scramble(candidate ^ scramble(position ^ scramble(place.seed)));
    let uniform = ((hash >> 9) as f32 + 0.5) / 8_388_608.0;

    -(-uniform.ln()).ln()
}

pub(super) fn pick(scores: &[f32], sampling: Sampling, place: Place) -> usize {
    let mut order = (0..scores.len())
        .filter(|&i| scores[i] > f32::NEG_INFINITY)
        .collect::<Vec<_>>();

    let best = order
        .iter()
        .map(|&i| scores[i])
        .fold(f32::NEG_INFINITY, f32::max);
    let key = |i: usize| (scores[i] - best) / sampling.temperature;
    let whole = order.iter().map(|&i| key(i).exp()).sum::<f32>();

    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
    order.truncate(sampling.top_k.max(1) as usize);

    let mut mass = 0.0;
    let mut winner = (f32::NEG_INFINITY, 0);

    for (rank, &candidate) in order.iter().enumerate() {
        if rank > 0 && mass >= whole * sampling.top_p {
            break;
        }

        let value = key(candidate) + noise(place, candidate as u32);

        if value > winner.0 {
            winner = (value, candidate);
        }
        mass += key(candidate).exp();
    }
    winner.1
}

#[cfg(test)]
mod tests {
    use super::{Place, Sampling, pick};

    fn place(frame: u32) -> Place {
        Place {
            seed: 7,
            frame,
            book: 0,
        }
    }

    #[test]
    fn greedy_and_a_narrow_nucleus_always_take_the_best_score() {
        let scores = [0.1, 3.0, 2.9, f32::NEG_INFINITY];
        let nucleus = Sampling {
            top_k: 4,
            top_p: 0.2,
            ..Sampling::GREEDY
        };

        for frame in 0..200 {
            assert_eq!(pick(&scores, Sampling::GREEDY, place(frame)), 1);
            assert_eq!(pick(&scores, nucleus, place(frame)), 1);
        }
    }

    #[test]
    fn draws_follow_the_softmax_and_repeat_for_the_same_place() {
        let scores = [0.0, 1.0, 2.0];
        let sampling = Sampling {
            top_k: 3,
            ..Sampling::GREEDY
        };
        let draws = 20_000;
        let mut counts = [0; 3];

        for frame in 0..draws {
            counts[pick(&scores, sampling, place(frame))] += 1;
        }

        let whole = scores.iter().map(|x: &f32| x.exp()).sum::<f32>();

        for (count, score) in counts.iter().zip(scores) {
            let share = *count as f32 / draws as f32;

            assert!((share - score.exp() / whole).abs() < 0.015, "{counts:?}");
        }

        assert_eq!(
            pick(&scores, sampling, place(3)),
            pick(&scores, sampling, place(3))
        );
    }

    #[test]
    fn excluded_scores_are_never_drawn() {
        let scores = [f32::NEG_INFINITY, 0.0, f32::NEG_INFINITY, 0.0];
        let sampling = Sampling {
            top_k: 50,
            temperature: 5.0,
            ..Sampling::GREEDY
        };

        assert!((0..500).all(|frame| pick(&scores, sampling, place(frame)) % 2 == 1));
    }
}
