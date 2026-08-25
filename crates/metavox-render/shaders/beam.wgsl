// Gateway beam shader — MC `rendertype_beacon_beam` (BEACON_BEAM_OPAQUE /
// BEACON_BEAM_TRANSLUCENT): beam texture × per-vertex color (full color for
// the solid strips, alpha-32 color for the glow tube). Fog is omitted.

struct CameraUniform {
    view_proj: mat4x4<f32>,
    position: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var beam_tex: texture_2d<f32>;
@group(1) @binding(1)
var beam_sampler: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) texcoord: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) texcoord: vec2<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip = camera.view_proj * vec4<f32>(in.position, 1.0);
    out.color = in.color;
    out.texcoord = in.texcoord;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return textureSample(beam_tex, beam_sampler, in.texcoord) * in.color;
}
