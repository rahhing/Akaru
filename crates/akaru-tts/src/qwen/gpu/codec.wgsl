struct Params {
    length: u32,
    channels: u32,
    inputs: u32,
    taps: u32,
    dilation: u32,
    stride: u32,
    skip: u32,
    eps: f32,
    reserved_a: u32,
    reserved_b: u32,
    reserved_c: u32,
    reserved_d: u32,
}

@group(0) @binding(0) var<storage, read> weights: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read> input: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> output: array<vec4<f32>>;
@group(1) @binding(0) var<uniform> params: Params;

var<workgroup> parts: array<vec2<f32>, 64>;
var<workgroup> scores: array<f32, 64>;

fn sine(angle: vec4<f32>) -> vec4<f32> {
    let turns = angle * 0.3183098861837907;
    let x = (turns - round(turns)) * 3.141592653589793;
    let y = x * x;

    return x * (1.0 + y * (-0.16666667 + y * (0.008333333 + y * (-0.0001984127 + y * 2.7557319e-6))));
}

@compute @workgroup_size(8, 8)
fn convolve(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.length || id.y >= params.channels {
        return;
    }

    let moved = params.stride > 1u;
    let time = id.x / params.stride;
    let phase = id.x % params.stride;
    let count = select(params.taps, params.taps / params.stride, moved);
    let kernel = id.y * params.taps;
    var sum = weights[params.channels * params.taps * params.inputs * 4u + id.y];

    for (var tap = 0u; tap < count; tap++) {
        let back = tap * params.dilation;

        if back > time {
            break;
        }

        let place = select(params.taps - 1u - tap, phase + tap * params.stride, moved);
        let weight = (kernel + place) * params.inputs * 4u;
        let source = (time - back) * params.inputs;

        for (var i = 0u; i < params.inputs; i++) {
            let x = input[source + i];
            let at = weight + i * 4u;

            sum += weights[at] * x.x + weights[at + 1u] * x.y;
            sum += weights[at + 2u] * x.z + weights[at + 3u] * x.w;
        }
    }

    output[id.x * params.channels + id.y] = sum;
}

@compute @workgroup_size(8, 8)
fn depthwise(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.length || id.y >= params.channels {
        return;
    }

    var sum = weights[params.channels * params.taps + id.y];

    for (var tap = 0u; tap < params.taps; tap++) {
        if tap > id.x {
            break;
        }
        sum += weights[id.y * params.taps + params.taps - 1u - tap]
            * input[(id.x - tap) * params.channels + id.y];
    }

    output[id.x * params.channels + id.y] = sum;
}

@compute @workgroup_size(8, 8)
fn snake(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.length || id.y >= params.channels {
        return;
    }

    let x = input[(id.x + params.skip) * params.channels + id.y];
    let wave = sine(x * weights[id.y]);

    output[id.x * params.channels + id.y] = x + wave * wave * weights[params.channels + id.y];
}

@compute @workgroup_size(8, 8)
fn accumulate(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.length || id.y >= params.channels {
        return;
    }

    let at = id.x * params.channels + id.y;

    output[at] += input[at] * weights[id.y];
}

@compute @workgroup_size(8, 8)
fn smooth_gate(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.length || id.y >= params.channels {
        return;
    }

    let x = input[id.x * params.channels + id.y];
    let z = abs(x) * 0.7071067811865476;
    let t = 1.0 / (1.0 + 0.3275911 * z);
    let tail = t * (0.254829592 + t * (-0.284496736 + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429))));
    let erf = sign(x) * (1.0 - tail * exp(-z * z));

    output[id.x * params.channels + id.y] = 0.5 * x * (1.0 + erf);
}

@compute @workgroup_size(8, 8)
fn paired_gate(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.length || id.y >= params.channels {
        return;
    }

    let start = id.x * params.channels * 2u;
    let open = input[start + id.y];
    let value = input[start + params.channels + id.y];

    output[id.x * params.channels + id.y] = value * open / (1.0 + exp(-open));
}

fn normalize_row(id: u32, row: u32, centered: bool) {
    let start = row * params.channels;
    var sums = vec2<f32>(0.0);

    for (var i = id; i < params.channels; i += 64u) {
        let x = input[start + i];

        sums += vec2<f32>(dot(x, vec4<f32>(1.0)), dot(x, x));
    }

    parts[id] = sums;
    workgroupBarrier();
    sums = vec2<f32>(0.0);

    for (var i = 0u; i < 64u; i++) {
        sums += parts[i];
    }

    let count = f32(params.channels * 4u);
    let mean = select(0.0, sums.x / count, centered);
    let factor = inverseSqrt(sums.y / count - mean * mean + params.eps);

    for (var i = id; i < params.channels; i += 64u) {
        let scaled = (input[start + i] - mean) * factor * weights[i];

        output[start + i] = scaled + select(
            vec4<f32>(0.0),
            weights[params.channels + i],
            centered,
        );
    }
}

@compute @workgroup_size(64)
fn center(@builtin(local_invocation_index) id: u32, @builtin(workgroup_id) group: vec3<u32>) {
    normalize_row(id, group.x, true);
}

@compute @workgroup_size(64)
fn level(@builtin(local_invocation_index) id: u32, @builtin(workgroup_id) group: vec3<u32>) {
    normalize_row(id, group.x, false);
}

fn rotated(at: u32, place: u32, i: u32) -> array<vec4<f32>, 2> {
    let low = input[at + i];
    let high = input[at + 8u + i];
    let cosine = weights[place * 16u + i];
    let sine_value = weights[place * 16u + 8u + i];

    return array<vec4<f32>, 2>(
        low * cosine - high * sine_value,
        low * sine_value + high * cosine,
    );
}

@compute @workgroup_size(64)
fn listen(@builtin(local_invocation_index) id: u32, @builtin(workgroup_id) group: vec3<u32>) {
    let head = group.x;
    let token = group.y;
    let query = token * 768u + head * 16u;
    let length = min(token + 1u, 64u);
    var best = -1e30;

    if id < length {
        let key = id * 768u + 256u + head * 16u;
        var sum = 0.0;

        for (var i = 0u; i < 8u; i++) {
            let q = rotated(query, token, i);
            let k = rotated(key, id, i);

            sum += dot(q[0], k[0]) + dot(q[1], k[1]);
        }

        scores[id] = sum * 0.125;
    }
    workgroupBarrier();

    for (var i = 0u; i < length; i++) {
        best = max(best, scores[i]);
    }
    if id < 16u {
        var sum = vec4<f32>(0.0);
        var total = 0.0;

        for (var i = 0u; i < length; i++) {
            let share = exp(scores[i] - best);

            total += share;
            sum += share * input[i * 768u + 512u + head * 16u + id];
        }

        output[token * 256u + head * 16u + id] = sum / total;
    }
}
