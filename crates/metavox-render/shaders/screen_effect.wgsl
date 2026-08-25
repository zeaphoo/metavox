// Screen effect overlay shader — MC ScreenEffectRenderer / Gui blits.
// Fullscreen (or screen-space) textured quads drawn in NDC with the
// depth test always passing; color multiplies the texture sample.

struct VOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@group(0) @binding(0) var overlay_tex: texture_2d<f32>;
@group(0) @binding(1) var overlay_smp: sampler;

@vertex
fn vs_main(
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
) -> VOut {
    var out: VOut;
    out.clip_position = vec4<f32>(pos, 0.0, 1.0);
    out.uv = uv;
    out.color = color;
    return out;
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    return textureSample(overlay_tex, overlay_smp, in.uv) * in.color;
}
