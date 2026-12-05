// SPDX-License-Identifier: MIT
// Cardboard's lenses (docs/RENDERING.md): the side-by-side picture, drawn into a texture first, bent
// inwards around each half's middle (barrel), so that the viewer's lenses, which bend outwards
// (pincushion), show straight lines straight. A point at distance r from a half's middle (in the
// lens's units: `reach` at the half's left and right edges) takes the picture from
// r·(1 + k1·r² + k2·r⁴); beyond the picture it is black.

struct Lens {
    // A half's width against its height, the lens's coefficients, and r at a half's side edges.
    aspect: f32,
    k1: f32,
    k2: f32,
    reach: f32,
};

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var smooth_: sampler;
@group(0) @binding(2) var<uniform> lens: Lens;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> Out {
    // One triangle over the whole target.
    let xy = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    var out: Out;
    out.pos = vec4<f32>(xy * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2<f32>(xy.x, 1.0 - xy.y);
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    let half = select(0.0, 0.5, in.uv.x >= 0.5);
    let x = (in.uv.x - half) * 2.0;
    // From the half's middle, in the lens's units (`reach` at the side edges).
    let p = vec2<f32>((x - 0.5) * 2.0, (in.uv.y - 0.5) * 2.0 / lens.aspect) * lens.reach;
    let r2 = dot(p, p);
    let q = p * (1.0 + lens.k1 * r2 + lens.k2 * r2 * r2) / lens.reach;
    let s = vec2<f32>(q.x * 0.5 + 0.5, q.y * lens.aspect * 0.5 + 0.5);
    let c = textureSampleLevel(picture, smooth_, vec2<f32>(half + s.x * 0.5, s.y), 0.0);
    if s.x < 0.0 || s.x > 1.0 || s.y < 0.0 || s.y > 1.0 {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    return c;
}
