// SPDX-License-Identifier: MIT
// The overlay (touch buttons): one instance per circle, in target pixels, blended over the picture
// with a soft edge one pixel wide.

/// Padded to 16 bytes: WebGL2 binds uniform buffers only in whole 16-byte rows.
struct Screen {
    size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> screen: Screen;

struct Instance {
    @location(0) circle: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) at: vec2<f32>,
    @location(1) @interpolate(flat) circle: vec3<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
};

@vertex
fn vs(@builtin(vertex_index) v: u32, i: Instance) -> Out {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    );
    let at = i.circle.xy + corners[v] * (i.circle.z + 1.0);
    var o: Out;
    o.pos = vec4<f32>(at.x / screen.size.x * 2.0 - 1.0, 1.0 - at.y / screen.size.y * 2.0, 0.0, 1.0);
    o.at = at;
    o.circle = i.circle;
    o.color = i.color;
    return o;
}

@fragment
fn fs(o: Out) -> @location(0) vec4<f32> {
    let d = distance(o.at, o.circle.xy);
    let a = clamp(o.circle.z - d + 0.5, 0.0, 1.0) * o.color.a;
    return vec4<f32>(o.color.rgb, a);
}
