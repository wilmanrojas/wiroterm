struct Uniforms {
    screen_size: vec2<f32>,
    pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> u: Uniforms;

struct VsIn {
    @location(0) corner: vec2<f32>,
    @location(1) pos:    vec2<f32>,
    @location(2) size:   vec2<f32>,
    @location(3) color:  vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0)       color:    vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let world = in.pos + in.corner * in.size;
    let ndc = vec2<f32>(
        world.x / u.screen_size.x * 2.0 - 1.0,
        1.0 - world.y / u.screen_size.y * 2.0,
    );
    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return in.color;
}
