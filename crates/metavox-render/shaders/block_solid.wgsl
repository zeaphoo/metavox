// Solid block rendering shader.
// Maps to Minecraft's `rendertype_solid` GLSL shader.
// Uses a texture atlas with per-vertex UVs + camera uniform + linear fog.

struct CameraUniform {
    view_proj: mat4x4<f32>,
    position: vec4<f32>,
    fog_color: vec4<f32>,
    fog_params: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var t_atlas: texture_2d<f32>;
@group(1) @binding(1)
var s_atlas: sampler;

@group(2) @binding(0)
var t_lightmap: texture_2d<f32>;
@group(2) @binding(1)
var s_lightmap: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) texcoord: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) normal: u32,
    @location(4) lightmap: u32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) texcoord: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world_pos: vec3<f32>,
    @location(3) lightmap_uv: vec2<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(in.position, 1.0);
    out.texcoord = in.texcoord;
    out.color = in.color;
    out.world_pos = in.position;
    // Unpack lightmap coord: block = bits 4-7, sky = bits 20-23.
    let block_f = f32((in.lightmap >> 4u) & 0xFu);
    let sky_f = f32((in.lightmap >> 20u) & 0xFu);
    out.lightmap_uv = vec2<f32>((block_f + 0.5) / 16.0, (sky_f + 0.5) / 16.0);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let tex_color = textureSample(t_atlas, s_atlas, in.texcoord);
    // Alpha cutout — matches MC's `cutout` render type (plants, leaves).
    if (tex_color.a < 0.5) {
        discard;
    }
    let lm = textureSample(t_lightmap, s_lightmap, in.lightmap_uv);
    let base = tex_color * in.color * lm;

    // Linear fog
    let dist = length(in.world_pos - camera.position.xyz);
    let fog_start = camera.fog_params.x;
    let fog_end = camera.fog_params.y;
    let fog_factor = clamp((dist - fog_start) / (fog_end - fog_start), 0.0, 1.0);
    let final_color = mix(base.rgb, camera.fog_color.rgb, fog_factor);

    return vec4<f32>(final_color, base.a);
}
