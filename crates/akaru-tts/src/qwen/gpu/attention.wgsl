const QUERY_HEADS: u32 = 16u;
const KEY_HEADS: u32 = 8u;
const HEADS: u32 = 32u;
const BLOCKS: u32 = 32u;
const HALF: u32 = 16u;
const CAPACITY: u32 = 1024u;
const VALUES: u32 = KEY_HEADS * CAPACITY * BLOCKS;

@group(0) @binding(0) var<storage, read> scale: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read> rotation: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> projected: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> cache: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> context: array<vec4<f32>>;

var<workgroup> squares: array<f32, 16>;
var<workgroup> scores: array<f32, 1024>;
var<workgroup> parts: array<f32, 64>;

@compute @workgroup_size(16)
fn remember(
    @builtin(local_invocation_index) id: u32,
    @builtin(workgroup_id) group: vec3<u32>,
) {
    let head = group.x;
    let token = group.y;
    let source = (token * HEADS + head) * BLOCKS;
    let low = projected[source + id];
    let high = projected[source + HALF + id];
    let position = step_.position + token;

    squares[id] = dot(low, low) + dot(high, high);
    workgroupBarrier();

    if head >= QUERY_HEADS + KEY_HEADS {
        let at = VALUES + ((head - QUERY_HEADS - KEY_HEADS) * CAPACITY + position) * BLOCKS + id;

        cache[at] = low;
        cache[at + HALF] = high;
        return;
    }

    var total = 0.0;

    for (var i = 0u; i < HALF; i++) {
        total += squares[i];
    }

    let factor = inverseSqrt(total / 128.0 + 1e-6);
    let is_key = head >= QUERY_HEADS;
    let norm = select(0u, BLOCKS, is_key);
    let a = low * factor * scale[norm + id];
    let b = high * factor * scale[norm + HALF + id];
    let cosine = rotation[position * BLOCKS + id];
    let sine = rotation[position * BLOCKS + HALF + id];
    let turned_low = a * cosine - b * sine;
    let turned_high = a * sine + b * cosine;

    if is_key {
        let at = ((head - QUERY_HEADS) * CAPACITY + position) * BLOCKS + id;

        cache[at] = turned_low;
        cache[at + HALF] = turned_high;
    } else {
        projected[source + id] = turned_low;
        projected[source + HALF + id] = turned_high;
    }
}

@compute @workgroup_size(64)
fn attend(
    @builtin(local_invocation_index) id: u32,
    @builtin(workgroup_id) group: vec3<u32>,
) {
    let head = group.x;
    let token = group.y;
    let length = min(step_.position + token + 1u, CAPACITY);
    let query = (token * HEADS + head) * BLOCKS;
    let bank = (head / 2u) * CAPACITY * BLOCKS;
    var q: array<vec4<f32>, 32>;
    var best = -1e30;

    for (var i = 0u; i < BLOCKS; i++) {
        q[i] = projected[query + i];
    }

    for (var p = id; p < length; p += 64u) {
        let key = bank + p * BLOCKS;
        var sum = 0.0;

        for (var i = 0u; i < BLOCKS; i++) {
            sum += dot(q[i], cache[key + i]);
        }

        let score = sum * 0.08838834764831845;

        scores[p] = score;
        best = max(best, score);
    }

    parts[id] = best;
    workgroupBarrier();

    for (var i = 0u; i < 64u; i++) {
        best = max(best, parts[i]);
    }

    workgroupBarrier();

    var share = 0.0;

    for (var p = id; p < length; p += 64u) {
        let weight = exp(scores[p] - best);

        scores[p] = weight;
        share += weight;
    }

    parts[id] = share;
    workgroupBarrier();

    var total = 0.0;

    for (var i = 0u; i < 64u; i++) {
        total += parts[i];
    }

    if id < BLOCKS {
        let value = VALUES + bank + id;
        var sum = vec4<f32>(0.0);

        for (var p = 0u; p < length; p++) {
            sum += scores[p] * cache[value + p * BLOCKS];
        }

        context[(token * QUERY_HEADS + head) * BLOCKS + id] = sum / total;
    }
}
