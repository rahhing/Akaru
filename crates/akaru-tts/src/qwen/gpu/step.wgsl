struct Step {
    position: u32,
    tokens: u32,
    frame: u32,
    book: u32,
    seed: u32,
    top_k: u32,
    temperature: f32,
    top_p: f32,
    penalty: f32,
    reserved_a: u32,
    reserved_b: u32,
    reserved_c: u32,
}

@group(1) @binding(0) var<uniform> step_: Step;

fn even(x: vec4<u32>) -> vec4<f32> {
    return bitcast<vec4<f32>>(x << vec4<u32>(16u));
}

fn odd(x: vec4<u32>) -> vec4<f32> {
    return bitcast<vec4<f32>>(x & vec4<u32>(0xffff0000u));
}
