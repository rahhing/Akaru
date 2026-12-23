struct Shape {
    rows: u32,
    blocks: u32,
    last_only: u32,
    reserved: u32,
}

@group(0) @binding(0) var<storage, read> weights: array<vec4<u32>>;
@group(0) @binding(1) var<storage, read> input: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> output: array<f32>;
@group(0) @binding(3) var<uniform> shape: Shape;

fn product(row: u32, token: u32) -> f32 {
    let weight = row * shape.blocks;
    let source = token * shape.blocks * 2u;
    var total = vec4<f32>(0.0);

    for (var i = 0u; i < shape.blocks; i++) {
        let w = weights[weight + i];
        let a = input[source + i * 2u];
        let b = input[source + i * 2u + 1u];

        total = fma(even(w), vec4<f32>(a.xz, b.xz), total);
        total = fma(odd(w), vec4<f32>(a.yw, b.yw), total);
    }

    return dot(total, vec4<f32>(1.0));
}

@compute @workgroup_size(64)
fn project(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= shape.rows {
        return;
    }

    let token = select(id.y, step_.tokens - 1u, shape.last_only == 1u);

    output[id.y * shape.rows + id.x] = product(id.x, token);
}

@compute @workgroup_size(64)
fn gate(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= shape.rows {
        return;
    }

    let open = product(id.x, id.y);
    let value = product(shape.rows + id.x, id.y);

    output[id.y * shape.rows + id.x] = value * open / (1.0 + exp(-open));
}
