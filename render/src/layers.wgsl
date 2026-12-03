// SPDX-License-Identifier: MIT
// The layers (docs/RENDERING.md): one instance per quad, back to front. A quad is moved by its
// parallax times the pass's shift (an eye: -1 or +1 horizontally; tilt: both axes) and samples
// the atlas texel for texel; alpha 0 is transparent. In anaglyph passes the colour becomes its
// brightness and the pipeline's write mask picks the eye's channels.

struct Pass {
    shift: vec2<f32>,
    eye_mask: u32,
    mono: u32,
    layers: f32,
    _pad: u32,
};

@group(0) @binding(0) var<uniform> pass_: Pass;
@group(0) @binding(1) var atlas: texture_2d<f32>;

struct Instance {
    @location(0) rect: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) parallax: f32,
    @location(3) eyes: u32,
    @location(4) solid: u32,
    @location(5) layers_shift: f32,
};

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) solid: u32,
};

const SCREEN: vec2<f32> = vec2<f32>(384.0, 224.0);

@vertex
fn vs(@builtin(vertex_index) vi: u32, q: Instance) -> Out {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[vi];
    var out: Out;
    out.uv = q.uv + c * q.rect.zw;
    out.solid = q.solid;
    if (q.eyes & pass_.eye_mask) == 0u {
        out.pos = vec4<f32>(2.0, 2.0, 0.0, 1.0);
        return out;
    }
    let e = pass_.layers * q.layers_shift;
    let p = q.rect.xy + c * q.rect.zw + vec2<f32>(e, 0.0) + pass_.shift * (q.parallax + e);
    out.pos = vec4<f32>(p.x / SCREEN.x * 2.0 - 1.0, 1.0 - p.y / SCREEN.y * 2.0, 0.0, 1.0);
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    var c: vec4<f32>;
    if in.solid != 0u {
        c = unpack4x8unorm(in.solid);
    } else {
        c = textureLoad(atlas, vec2<i32>(floor(in.uv)), 0);
    }
    if c.a == 0.0 {
        discard;
    }
    if pass_.mono != 0u {
        // The brightest channel: the plain red picture keeps its full range.
        let l = max(c.r, max(c.g, c.b));
        c = vec4<f32>(l, l, l, 1.0);
    }
    return vec4<f32>(c.rgb, 1.0);
}
