const CODES: u32 = 2048u;
const END: u32 = 2150u;
const CANDIDATES: u32 = 2049u;
const EXCLUDED: f32 = -1e30;

@group(0) @binding(0) var<storage, read> embedding: array<vec4<u32>>;
@group(0) @binding(1) var<storage, read_write> logits: array<f32>;
@group(0) @binding(2) var<storage, read_write> keys: array<f32>;
@group(0) @binding(3) var<storage, read_write> codes: array<u32>;
@group(0) @binding(4) var<storage, read_write> seen: array<u32>;
@group(0) @binding(5) var<storage, read_write> residual: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read_write> total: array<vec4<f32>>;
@group(0) @binding(7) var<storage, read> state: array<vec4<f32>>;

var<workgroup> best: array<vec2<f32>, 64>;
var<workgroup> chosen: u32;

fn scramble(value: u32) -> u32 {
    let mixed = value * 747796405u + 2891336453u;
    let word = ((mixed >> ((mixed >> 28u) + 4u)) ^ mixed) * 277803737u;

    return (word >> 22u) ^ word;
}

fn noise(candidate: u32) -> f32 {
    let place = step_.frame * 16u + step_.book;
    let hash = scramble(candidate ^ scramble(place ^ scramble(step_.seed)));
    let uniform_value = (f32(hash >> 9u) + 0.5) / 8388608.0;

    return -log(-log(uniform_value));
}

fn score(candidate: u32) -> f32 {
    if step_.book > 0u {
        return select(EXCLUDED, logits[candidate], candidate < CODES);
    }
    if candidate == CODES {
        return select(EXCLUDED, logits[END], step_.frame >= 2u);
    }

    let value = logits[candidate];

    if seen[candidate] == 0u {
        return value;
    }

    return select(value / step_.penalty, value * step_.penalty, value < 0.0);
}

@compute @workgroup_size(64)
fn weigh(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x < CANDIDATES {
        keys[id.x] = score(id.x) / step_.temperature;
    }
}

@compute @workgroup_size(64)
fn rank(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= CANDIDATES {
        return;
    }

    let own = keys[id.x];
    var above = 0u;
    var mass = 0.0;
    var whole = 0.0;

    for (var i = 0u; i < CANDIDATES; i++) {
        let other = keys[i];
        let weight = exp(min(other - own, 60.0));

        whole += weight;

        if other > own {
            above += 1u;
            mass += weight;
        }
    }

    let kept = own > EXCLUDED * 0.5 && above < step_.top_k && mass < whole * step_.top_p;

    logits[id.x] = select(EXCLUDED, own + noise(id.x), kept || above == 0u);
}

@compute @workgroup_size(64)
fn choose(@builtin(local_invocation_index) id: u32) {
    var winner = vec2<f32>(EXCLUDED * 2.0, 0.0);

    for (var i = id; i < CANDIDATES; i += 64u) {
        if logits[i] > winner.x {
            winner = vec2<f32>(logits[i], f32(i));
        }
    }

    best[id] = winner;
    workgroupBarrier();

    for (var i = 0u; i < 64u; i++) {
        if best[i].x > winner.x || (best[i].x == winner.x && best[i].y < winner.y) {
            winner = best[i];
        }
    }

    let code = u32(winner.y);

    if id == 0u {
        codes[step_.frame * 16u + step_.book] = code;

        if step_.book == 0u {
            seen[code] = 1u;
        }
    }

    for (var i = id; i < 128u; i += 64u) {
        let packed = embedding[code * 128u + i];
        let a = even(packed);
        let b = odd(packed);
        let first = vec4<f32>(a.x, b.x, a.y, b.y);
        let second = vec4<f32>(a.z, b.z, a.w, b.w);

        if step_.book == 0u {
            let hidden = (step_.tokens - 1u) * 256u + i * 2u;

            residual[i * 2u] = state[hidden];
            residual[i * 2u + 1u] = state[hidden + 1u];
            residual[256u + i * 2u] = first;
            residual[256u + i * 2u + 1u] = second;
            total[i * 2u] = first;
            total[i * 2u + 1u] = second;
        } else {
            residual[i * 2u] = first;
            residual[i * 2u + 1u] = second;
            total[i * 2u] += first;
            total[i * 2u + 1u] += second;
        }
    }
}

@compute @workgroup_size(64)
fn resume(@builtin(global_invocation_id) id: vec3<u32>) {
    residual[id.x] = total[id.x] + bitcast<vec4<f32>>(embedding[id.x]);
}
