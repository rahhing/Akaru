use candle_core::{IndexOp, Module, Result, Tensor};
use candle_nn::{LSTMConfig, RNN, VarBuilder, linear, lstm, ops, rnn::Direction};

use super::layers::{adaptive_norm, conv, layer_norm};

fn albert(weights: VarBuilder<'_>, ids: &Tensor) -> Result<Tensor> {
    let length = ids.dim(0)?;
    let emb = weights.pp("bert.embeddings");
    let word = emb
        .get((178, 128), "word_embeddings.weight")?
        .index_select(ids, 0)?;

    let position = emb
        .get((512, 128), "position_embeddings.weight")?
        .narrow(0, 0, length)?;
    let kind = emb.get((2, 128), "token_type_embeddings.weight")?.i(0)?;

    let embedded = (word.broadcast_add(&kind)? + position)?;
    let normalized = layer_norm(emb.pp("LayerNorm"), &embedded, 1e-12)?;
    let encoder = weights.pp("bert.encoder");

    let mut hidden =
        linear(128, 768, encoder.pp("embedding_hidden_mapping_in"))?.forward(&normalized)?;
    let layer = encoder.pp("albert_layer_groups.0.albert_layers.0");
    let attention = layer.pp("attention");
    let project = |input: &Tensor, name: &str| {
        linear(768, 768, attention.pp(name))?
            .forward(input)?
            .reshape((length, 12, 64))?
            .transpose(0, 1)?
            .contiguous()
    };

    for _ in 0..12 {
        let query = project(&hidden, "query")?;
        let key = project(&hidden, "key")?;
        let value = project(&hidden, "value")?;

        let logits = (query.matmul(&key.t()?)? / 8.0)?;
        let context = ops::softmax_last_dim(&logits)?
            .matmul(&value)?
            .transpose(0, 1)?
            .reshape((length, 768))?;
        let dense = linear(768, 768, attention.pp("dense"))?.forward(&context)?;
        let attended = layer_norm(attention.pp("LayerNorm"), &(hidden + dense)?, 1e-12)?;
        let ffn = linear(768, 2048, layer.pp("ffn"))?
            .forward(&attended)?
            .gelu()?;
        let output = linear(2048, 768, layer.pp("ffn_output"))?.forward(&ffn)?;

        hidden = layer_norm(
            layer.pp("full_layer_layer_norm"),
            &(attended + output)?,
            1e-12,
        )?;
    }

    linear(768, 512, weights.pp("bert_encoder"))?.forward(&hidden)
}

fn recurrent(weights: VarBuilder<'_>, x: &Tensor) -> Result<Tensor> {
    let (length, channels) = x.dims2()?;

    let run = |direction, reverse| -> Result<Tensor> {
        let layer = lstm(
            channels,
            256,
            LSTMConfig {
                direction,
                ..Default::default()
            },
            weights.clone(),
        )?;
        let mut state = layer.zero_state(1)?;
        let mut output = Vec::with_capacity(length);

        for i in 0..length {
            let index = if reverse { length - 1 - i } else { i };

            state = layer.step(&x.narrow(0, index, 1)?, &state)?;
            output.push(state.h.clone());
        }
        if reverse {
            output.reverse();
        }
        Tensor::cat(&output, 0)
    };
    let (forward, backward) = rayon::join(
        || run(Direction::Forward, false),
        || run(Direction::Backward, true),
    );

    Tensor::cat(&[forward?, backward?], 1)
}

pub(super) fn durations(
    weights: VarBuilder<'_>,
    ids: &Tensor,
    style: &Tensor,
    speed: f32,
) -> Result<(Tensor, Vec<usize>)> {
    let predictor = weights.pp("predictor");
    let lstms = predictor.pp("text_encoder.lstms");
    let speaker = style.broadcast_as((ids.dim(0)?, 128))?;
    let mut encoded = Tensor::cat(&[albert(weights, ids)?, speaker.clone()], 1)?;

    for i in [0, 2, 4] {
        let x = recurrent(lstms.pp(i), &encoded)?;
        let x = adaptive_norm(lstms.pp(i + 1), &x, style, false)?;

        encoded = Tensor::cat(&[&x, &speaker], 1)?;
    }

    let x = recurrent(predictor.pp("lstm"), &encoded)?;
    let projection = linear(512, 50, predictor.pp("duration_proj.linear_layer"))?.forward(&x)?;
    let counts = ops::sigmoid(&projection)?
        .sum(1)?
        .to_vec1::<f32>()?
        .into_iter()
        .map(|value| (value / speed).round_ties_even().max(1.0) as usize)
        .collect();

    Ok((encoded, counts))
}

pub(super) fn prosody(
    weights: VarBuilder<'_>,
    encoded: &Tensor,
    frames: &Tensor,
) -> Result<Tensor> {
    recurrent(
        weights.pp("predictor.shared"),
        &encoded.index_select(frames, 0)?,
    )?
    .t()?
    .contiguous()?
    .unsqueeze(0)
}

pub(super) fn text(weights: VarBuilder<'_>, ids: &Tensor, frames: &Tensor) -> Result<Tensor> {
    let encoder = weights.pp("text_encoder");
    let mut x = encoder
        .get((178, 512), "embedding.weight")?
        .index_select(ids, 0)?;

    for i in 0..3 {
        let cnn = encoder.pp("cnn").pp(i);
        let y = conv(cnn.pp(0), &x.t()?.contiguous()?.unsqueeze(0)?, 1, 1)?
            .squeeze(0)?
            .t()?
            .contiguous()?;
        let gamma = cnn.get(512, "1.gamma")?;
        let beta = cnn.get(512, "1.beta")?;

        x = ops::leaky_relu(&ops::layer_norm(&y, &gamma, &beta, 1e-5)?, 0.2)?;
    }
    recurrent(encoder.pp("lstm"), &x)?
        .index_select(frames, 0)?
        .t()?
        .contiguous()?
        .unsqueeze(0)
}
