// Sky object shader — sun, moon, stars, sunrise fan, dark disc.
// Ports MC 1.21.11 SkyRenderer: geometry is built around the origin and
// translated by the camera position each draw (infinite-distance dome).

struct CameraUniform {
    view_proj: mat4x4<f32>,
    position: vec4<f32>,
    fog_color: vec4<f32>,
    fog_params: vec4<f32>,
};

struct SkyTransform {
    model: mat4x4<f32>,
    tint: vec4<f32>,
    // x = 1.0 → sample atlas texture, 0.0 → vertex color only.
    // y = 1.0 → cloud fog fade; z = cloud fog end distance.
    flags: vec4<f32>,
    _pad0: vec4<f32>,
    _pad1: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var<uniform> transform: SkyTransform;

@group(2) @binding(0)
var atlas_tex: texture_2d<f32>;
@group(2) @binding(1)
var atlas_sampler: sampler;

struct VertexInput {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) flags: vec4<f32>,
    @location(3) view_dist: f32,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    let local = (transform.model * vec4<f32>(in.pos, 1.0)).xyz;
    let world = local + camera.position.xyz;
    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(world, 1.0);
    out.uv = in.uv;
    out.color = in.color * transform.tint;
    out.flags = transform.flags;
    out.view_dist = length(local);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    var color: vec4<f32>;
    if (in.flags.x > 0.5) {
        let tex = textureSample(atlas_tex, atlas_sampler, in.uv);
        color = tex * in.color;
    } else {
        color = in.color;
    }
    // MC rendertype_clouds.fsh: alpha *= 1 - linear_fog_value(d, 0, FogCloudsEnd)
    if (in.flags.y > 0.5) {
        color.a *= clamp(in.view_dist / in.flags.z, 0.0, 1.0);
    }
    if (color.a < 0.004) {
        discard;
    }
    return color;
}
