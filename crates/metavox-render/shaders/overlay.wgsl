// Screen overlay shader — fullscreen colored quad with alpha blending.
// Used for hurt flash, underwater tint, lava overlay, low-health pulse.

struct OverlayUniform {
    color: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> overlay: OverlayUniform;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    var out: VertexOutput;
    out.clip_position = vec4<f32>(positions[vertex_index], 0.0, 1.0);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return overlay.color;
}
