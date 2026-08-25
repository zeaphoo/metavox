// End portal / gateway cube shader — MC `rendertype_end_portal` (END_PORTAL /
// END_GATEWAY pipelines). The UVs are derived from the clip-space position of
// each fragment (projected, not per-vertex), stacked over 15 (portal) or 16
// (gateway) scrolling/rotating layers of end_portal.png over end_sky.png.

struct CameraUniform {
    view_proj: mat4x4<f32>,
    position: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var sky_tex: texture_2d<f32>;
@group(1) @binding(1)
var portal_tex: texture_2d<f32>;
@group(1) @binding(2)
var tex_sampler: sampler;

struct PortalParams {
    game_time: f32,
    layers: u32,
    _pad: vec2<u32>,
    // MC `rendertype_end_portal.fsh` COLORS; uploaded from the CPU side so the
    // loop can index them dynamically (WGSL forbids dynamic indexing of const
    // arrays, but uniform-buffer arrays allow it).
    colors: array<vec4<f32>, 16>,
};

@group(1) @binding(3)
var<uniform> params: PortalParams;

struct VertexInput {
    @location(0) position: vec3<f32>,
};

struct VertexOutput {
    @builtin(position) clip: vec4<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip = camera.view_proj * vec4<f32>(in.position, 1.0);
    return out;
}

// MC `mat2_rotate_z` (GLSL column-major mat2(cos, -sin, sin, cos)).
fn rotate_z(x: f32, y: f32, theta: f32) -> vec2<f32> {
    let c = cos(theta);
    let s = sin(theta);
    return vec2<f32>(x * c + y * s, -x * s + y * c);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let ndc = in.clip.xyz / in.clip.w;
    // MC `projection_from_position`: (0.5 * ndc + 1) in x/y.
    let p = vec2<f32>(0.5 * ndc.x + 1.0, 0.5 * ndc.y + 1.0);
    // MC `SCALE_TRANSLATE` (clip → [0.25, 0.75] uv space).
    var uv = vec2<f32>(0.5 * p.x + 0.25, 0.5 * p.y + 0.25);

    var color = textureSample(sky_tex, tex_sampler, p).rgb * params.colors[0].rgb;
    for (var i = 0u; i < params.layers; i++) {
        let layer = f32(i + 1u);
        // MC `end_portal_layer` translate.
        let t = uv + vec2<f32>(17.0 / layer, (2.0 + layer / 1.5) * params.game_time * 1.5);
        // MC: mat2_rotate_z(radians((layer*layer*4321 + layer*9) * 2)).
        let ang = radians((layer * layer * 4321.0 + layer * 9.0) * 2.0);
        let r = rotate_z(t.x, t.y, ang);
        // MC: mat2 scale = (4.5 - layer / 4.0) * 2.0.
        let k = (4.5 - layer / 4.0) * 2.0;
        let suv = r * k;
        color += textureSample(portal_tex, tex_sampler, suv).rgb * params.colors[i].rgb;
    }
    return vec4<f32>(color, 1.0);
}
