// Entity rendering shader — textured box models.
// Mirrors MC's entityCutoutNoCull: texture sample with alpha cutout + fog.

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

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) texcoord: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) normal: u32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) texcoord: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world_pos: vec3<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(in.position, 1.0);
    out.texcoord = in.texcoord;
    out.color = in.color;
    out.world_pos = in.position;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let tex_color = textureSample(t_atlas, s_atlas, in.texcoord);
    // Alpha cutout — matches MC's entity `cutout` behaviour.
    if (tex_color.a < 0.5) {
        discard;
    }
    let base = tex_color * in.color;

    // Linear fog
    let dist = length(in.world_pos - camera.position.xyz);
    let fog_start = camera.fog_params.x;
    let fog_end = camera.fog_params.y;
    let fog_factor = clamp((dist - fog_start) / (fog_end - fog_start), 0.0, 1.0);
    let final_color = mix(base.rgb, camera.fog_color.rgb, fog_factor);

    return vec4<f32>(final_color, base.a);
}
