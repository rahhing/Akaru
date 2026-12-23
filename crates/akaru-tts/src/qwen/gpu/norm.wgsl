const PART: u32 = 64u;

override blocks: u32 = 256u;

@group(0) @binding(0) var<storage, read> scale: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read> change: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> residual: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> output: array<vec4<f32>>;

var<workgroup> squares: array<f32, 64>;

fn normalize_token(id: u32, token: u32, add: bool) {
    let start = token * blocks;
    let count = blocks / PART;
    var values: array<vec4<f32>, 8>;
    var sum = 0.0;

    for (var i = 0u; i < count; i++) {
        let at = start + id * count + i;
        var value = residual[at];

        if add {
            value += change[at];
            residual[at] = value;
        }

        values[i] = value;
        sum += dot(value, value);
    }

    squares[id] = sum;
    workgroupBarrier();

    var total = 0.0;

    for (var i = 0u; i < PART; i++) {
        total += squares[i];
    }

    let factor = inverseSqrt(total / f32(blocks * 4u) + 1e-6);

    for (var i = 0u; i < count; i++) {
        let at = id * count + i;

        output[start + at] = values[i] * factor * scale[at];
    }
}

@compute @workgroup_size(64)
fn begin(
    @builtin(local_invocation_index) id: u32,
    @builtin(workgroup_id) group: vec3<u32>,
) {
    normalize_token(id, group.x, false);
}

@compute @workgroup_size(64)
fn combine(
    @builtin(local_invocation_index) id: u32,
    @builtin(workgroup_id) group: vec3<u32>,
) {
    normalize_token(id, group.x, true);
}
