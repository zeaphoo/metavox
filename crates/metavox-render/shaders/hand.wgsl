// First-person hand shader — renders arm in view space with a provided MVP.
// MC ItemInHandRenderer equivalent.

struct HandUniform {
    mvp: mat4x4<f32>,
    // x = 1.0 → flat vertex color, no texture sample (map frame / arrows).
    mode: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u_hand: HandUniform;

@group(1) @binding(0)
var t_atlas: texture_2d<f32>;
@group(1) @binding(1)
var s_atlas: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) texcoord: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) texcoord: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = u_hand.mvp * vec4<f32>(in.position, 1.0);
    out.texcoord = in.texcoord;
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    if (u_hand.mode.x > 0.5) {
        return in.color;
    }
    let tex = textureSample(t_atlas, s_atlas, in.texcoord);
    if (tex.a < 0.1) {
        discard;
    }
    return vec4<f32>(tex.rgb * in.color.rgb, tex.a);
}
