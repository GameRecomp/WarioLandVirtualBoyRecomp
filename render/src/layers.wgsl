// SPDX-License-Identifier: MIT
// The layers (docs/RENDERING.md): one instance per quad, back to front. A quad is moved by its
// parallax times the pass's shift (an eye: -1 or +1 horizontally; tilt: both axes) and samples
// the atlas texel for texel; alpha 0 is transparent. In anaglyph passes the colour becomes its
// brightness and the pipeline's write mask picks the eye's channels. With `smooth` the texels are
// enlarged by OmniScale (below) instead of drawn as squares. The output is premultiplied by alpha.

struct Pass {
    /// The view in screen pixels: left, top, width, height (the screen, or a wider view).
    view: vec4<f32>,
    shift: vec2<f32>,
    eye_mask: u32,
    mono: u32,
    layers: f32,
    smoothed: u32,
    /// Texels of the glyphs' texture per screen pixel.
    glyph_scale: f32,
    /// Smooth motion: how far back towards the frame before (0: the frame as it is).
    behind: f32,
};

@group(0) @binding(0) var<uniform> pass_: Pass;
@group(0) @binding(1) var atlas: texture_2d<f32>;
/// Letters from the outline font: coverage, drawn per size (render/src/glyphs.rs).
@group(0) @binding(2) var glyphs: texture_2d<f32>;
@group(0) @binding(3) var glyph_sampler: sampler;

struct Instance {
    @location(0) rect: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) parallax: f32,
    @location(3) eyes: u32,
    @location(4) solid: u32,
    @location(5) layers_shift: f32,
    @location(6) glyph: u32,
    @location(7) colors: vec3<u32>,
    /// Smooth motion: where the quad was a frame before (screen pixels from now), how far its
    /// content scrolled inside it (texels), the margin of texels around it.
    @location(8) motion: vec2<f32>,
    @location(9) scroll: vec2<f32>,
    @location(10) pad: f32,
};

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) solid: u32,
    /// The quad's texels in the atlas: smoothing samples only them (the edge repeats).
    @location(2) @interpolate(flat) lo: vec2<f32>,
    @location(3) @interpolate(flat) hi: vec2<f32>,
    @location(4) @interpolate(flat) glyph: u32,
    @location(5) @interpolate(flat) colors: vec3<u32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, q: Instance) -> Out {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[vi];
    var out: Out;
    // Between the frame before and this one: the window back along its step, the content
    // scrolled back inside it (into the margin).
    out.uv = q.uv + c * q.rect.zw + q.scroll * pass_.behind;
    out.solid = q.solid;
    out.glyph = q.glyph;
    out.colors = q.colors;
    out.lo = q.uv - vec2<f32>(q.pad);
    out.hi = q.uv + q.rect.zw - vec2<f32>(1.0, 1.0) + vec2<f32>(q.pad);
    if (q.eyes & pass_.eye_mask) == 0u {
        out.pos = vec4<f32>(2.0, 2.0, 0.0, 1.0);
        return out;
    }
    let e = pass_.layers * q.layers_shift;
    let p = q.rect.xy + c * q.rect.zw + q.motion * pass_.behind + vec2<f32>(e, 0.0)
        + pass_.shift * (q.parallax + e);
    let v = (p - pass_.view.xy) / pass_.view.zw;
    out.pos = vec4<f32>(v.x * 2.0 - 1.0, 1.0 - v.y * 2.0, 0.0, 1.0);
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    // An output pixel's diagonal in texels (taken here: derivatives need uniform control flow).
    let d = fwidth(in.uv);
    var c: vec4<f32>;
    if in.solid != 0u {
        c = unpack4x8unorm(in.solid);
    } else if in.glyph != 0u {
        c = letter(in.uv, in.colors);
    } else if pass_.smoothed != 0u {
        c = omniscale(in.uv, in.lo, in.hi, length(d));
    } else {
        c = textureLoad(atlas, vec2<i32>(floor(in.uv)), 0);
    }
    if c.a <= 0.0 {
        discard;
    }
    if pass_.mono != 0u {
        // The brightest channel: the plain red picture keeps its full range.
        let l = max(c.r, max(c.g, c.b));
        c = vec4<f32>(l, l, l, c.a);
    }
    return vec4<f32>(c.rgb * c.a, c.a);
}

/// The glyphs' coverage at `p` (screen pixels in their texture).
fn cover(p: vec2<f32>) -> f32 {
    return textureSampleLevel(glyphs, glyph_sampler, p * pass_.glyph_scale / 2048.0, 0.0).r;
}

/// `src` over `dst`, premultiplied.
fn over(src: vec4<f32>, dst: vec4<f32>) -> vec4<f32> {
    return src + dst * (1.0 - src.a);
}

/// A letter at `p`: its outline (the coverage one pixel around), its shadow (one pixel to the
/// right), its ink, each in its colour if it has one (alpha 0: none). Unpremultiplied.
fn letter(p: vec2<f32>, colors: vec3<u32>) -> vec4<f32> {
    let ink = unpack4x8unorm(colors.x);
    let shadow = unpack4x8unorm(colors.y);
    let outline = unpack4x8unorm(colors.z);
    var acc = vec4<f32>(0.0);
    if outline.a > 0.0 {
        var o = 0.0;
        for (var i = 0; i < 8; i++) {
            let a = f32(i) * 0.7853982;
            o = max(o, cover(p + vec2<f32>(cos(a), sin(a))));
        }
        acc = over(vec4<f32>(outline.rgb, 1.0) * o * outline.a, acc);
    }
    if shadow.a > 0.0 {
        acc = over(vec4<f32>(shadow.rgb, 1.0) * cover(p - vec2<f32>(1.0, 0.0)) * shadow.a, acc);
    }
    acc = over(vec4<f32>(ink.rgb, 1.0) * cover(p) * ink.a, acc);
    if acc.a <= 0.0 {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(acc.rgb / acc.a, acc.a);
}

// ---- OmniScale: pixel art enlarged by any factor, as a resolution independent picture ----
//
// Ported from SameBoy's `Shaders/OmniScale.fsh` through WarioLand3Recomp's Rust port
// (platform/src/omniscale.rs there), which carry this notice:
//
//   Copyright (c) 2015-2026 Lior Halphon
//
//   Permission is hereby granted, free of charge, to any person obtaining a copy of this software
//   and associated documentation files (the "Software"), to deal in the Software without
//   restriction, including without limitation the rights to use, copy, modify, merge, publish,
//   distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the
//   Software is furnished to do so, subject to the following conditions:
//
//   The above copyright notice and this permission notice shall be included in all copies or
//   substantial portions of the Software.
//
//   THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING
//   BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
//   NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
//   DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//   OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
//
// Every output pixel looks at the texel it lies in and the eight around it, from the corner of the
// texel it is nearest to; which of them differ from the texel (in the HQ colour space) makes a
// pattern, and the pattern picks how the corner is drawn: the texel, a blend towards a neighbour,
// or an edge through the corner, softened over one output pixel. Seven more texels decide a
// diagonal where the nine are not enough. Colours blend in linear light (gamma 2.2), premultiplied
// by alpha; transparency counts as a difference (WarioLand3Recomp's additions).

struct Tx {
    lin: vec4<f32>,
    hq: vec3<f32>,
    opaque: bool,
    raw: vec4<f32>,
};

var<private> lo_: vec2<i32>;
var<private> hi_: vec2<i32>;

fn tx(p: vec2<i32>) -> Tx {
    let raw = textureLoad(atlas, clamp(p, lo_, hi_), 0);
    let l = pow(raw.rgb, vec3<f32>(2.2));
    var t: Tx;
    t.lin = vec4<f32>(l * raw.a, raw.a);
    t.hq = vec3<f32>(
        0.250 * l.r + 0.250 * l.g + 0.250 * l.b,
        0.250 * l.r - 0.250 * l.b,
        -0.125 * l.r + 0.250 * l.g - 0.125 * l.b,
    );
    t.opaque = raw.a >= 0.5;
    t.raw = raw;
    return t;
}

fn differ(a: Tx, b: Tx) -> bool {
    if a.opaque != b.opaque {
        return true;
    }
    if !a.opaque {
        return false;
    }
    let e = abs(a.hq - b.hq);
    return e.x > 0.018 || e.y > 0.002 || e.z > 0.005;
}

/// The bits set in `x`: `countOneBits` by hand, as WebGL2's GLSL ES 3.00 has no `bitCount`.
fn ones(x: u32) -> u32 {
    var v = x - ((x >> 1u) & 0x55555555u);
    v = (v & 0x33333333u) + ((v >> 2u) & 0x33333333u);
    return (((v + (v >> 4u)) & 0x0F0F0F0Fu) * 0x01010101u) >> 24u;
}

fn pm(pattern: u32, m: u32, r: u32) -> bool {
    return (pattern & m) == r;
}

/// From `r` to `s` across a line at `dist`, `edge` and `width` wide.
fn across(r: vec4<f32>, s: vec4<f32>, dist: f32, edge: f32, width: f32) -> vec4<f32> {
    if dist < edge - width / 2.0 {
        return r;
    }
    if dist > edge + width / 2.0 {
        return s;
    }
    return mix(r, s, (dist - edge + width / 2.0) / width);
}

const SQRT_5: f32 = 2.236068;

/// The atlas at `uv` (texels) smoothed, sampling the texels `lo`..=`hi` only; `size`: an output
/// pixel's diagonal in texels. Unpremultiplied, gamma encoded, as `textureLoad` gives a texel.
fn omniscale(uv: vec2<f32>, lo: vec2<f32>, hi: vec2<f32>, size: f32) -> vec4<f32> {
    lo_ = vec2<i32>(lo);
    hi_ = vec2<i32>(hi);
    let t = vec2<i32>(floor(uv));
    let f = fract(uv);
    // The quarter: towards the corner the pixel is nearest to (o points away from it).
    var o = vec2<i32>(1, 1);
    var p = f;
    if f.x > 0.5 {
        o.x = -1;
        p.x = 1.0 - f.x;
    }
    if f.y > 0.5 {
        o.y = -1;
        p.y = 1.0 - f.y;
    }
    let n0 = tx(t + vec2<i32>(-o.x, -o.y));
    let n1 = tx(t + vec2<i32>(0, -o.y));
    let n2 = tx(t + vec2<i32>(o.x, -o.y));
    let n3 = tx(t + vec2<i32>(-o.x, 0));
    let n4 = tx(t);
    let n5 = tx(t + vec2<i32>(o.x, 0));
    let n6 = tx(t + vec2<i32>(-o.x, o.y));
    let n7 = tx(t + vec2<i32>(0, o.y));
    let n8 = tx(t + vec2<i32>(o.x, o.y));
    if all(n0.raw == n4.raw) && all(n1.raw == n4.raw) && all(n2.raw == n4.raw)
        && all(n3.raw == n4.raw) && all(n5.raw == n4.raw) && all(n6.raw == n4.raw)
        && all(n7.raw == n4.raw) && all(n8.raw == n4.raw) {
        return n4.raw;
    }
    var pattern = 0u;
    if differ(n0, n4) { pattern |= 1u; }
    if differ(n1, n4) { pattern |= 2u; }
    if differ(n2, n4) { pattern |= 4u; }
    if differ(n3, n4) { pattern |= 8u; }
    if differ(n5, n4) { pattern |= 16u; }
    if differ(n6, n4) { pattern |= 32u; }
    if differ(n7, n4) { pattern |= 64u; }
    if differ(n8, n4) { pattern |= 128u; }
    let d15 = differ(n1, n5);
    let d73 = differ(n7, n3);
    let d31 = differ(n3, n1);
    let d0 = differ(n0, n1) || differ(n0, n3);
    let w0 = n0.lin;
    let w1 = n1.lin;
    let w3 = n3.lin;
    let w4 = n4.lin;
    let px = p.x;
    let py = p.y;
    // The corner drawn as an edge between w1 and w3, used by several cases.
    var corner: vec4<f32>;
    if d0 {
        corner = mix(w1, w3, py - px + 0.5);
    } else {
        corner = mix(mix(w1 * 0.375 + w0 * 0.25 + w3 * 0.375, w3, py * 2.0), w1, px * 2.0);
    }
    var c: vec4<f32>;
    if (pm(pattern, 0xBFu, 0x37u) || pm(pattern, 0xDBu, 0x13u)) && d15 {
        c = mix(w4, w3, 0.5 - px);
    } else if (pm(pattern, 0xDBu, 0x49u) || pm(pattern, 0xEFu, 0x6Du)) && d73 {
        c = mix(w4, w1, 0.5 - py);
    } else if (pm(pattern, 0x0Bu, 0x0Bu) || pm(pattern, 0xFEu, 0x4Au) || pm(pattern, 0xFEu, 0x1Au)) && d31 {
        c = w4;
    } else if (pm(pattern, 0x6Fu, 0x2Au) || pm(pattern, 0x5Bu, 0x0Au) || pm(pattern, 0xBFu, 0x3Au)
        || pm(pattern, 0xDFu, 0x5Au) || pm(pattern, 0x9Fu, 0x8Au) || pm(pattern, 0xCFu, 0x8Au)
        || pm(pattern, 0xEFu, 0x4Eu) || pm(pattern, 0x3Fu, 0x0Eu) || pm(pattern, 0xFBu, 0x5Au)
        || pm(pattern, 0xBBu, 0x8Au) || pm(pattern, 0x7Fu, 0x5Au) || pm(pattern, 0xAFu, 0x8Au)
        || pm(pattern, 0xEBu, 0x8Au)) && d31 {
        c = mix(w4, mix(w4, w0, 0.5 - px), 0.5 - py);
    } else if pm(pattern, 0x0Bu, 0x08u) {
        c = mix(mix(w0 * 0.375 + w1 * 0.25 + w4 * 0.375, mix(w4, w1, 0.5), px * 2.0), w4, py * 2.0);
    } else if pm(pattern, 0x0Bu, 0x02u) {
        c = mix(mix(w0 * 0.375 + w3 * 0.25 + w4 * 0.375, mix(w4, w3, 0.5), py * 2.0), w4, px * 2.0);
    } else if pm(pattern, 0x2Fu, 0x2Fu) {
        let dist = length(vec2<f32>(px - 0.5, py - 0.5));
        if dist < 0.5 - size / 2.0 {
            c = w4;
        } else {
            c = across(w4, corner, dist, 0.5, size);
        }
    } else if pm(pattern, 0xBFu, 0x37u) || pm(pattern, 0xDBu, 0x13u) {
        c = across(mix(w3, w4, px + 0.5), w1, px - 2.0 * py, 0.0, size * SQRT_5);
    } else if pm(pattern, 0xDBu, 0x49u) || pm(pattern, 0xEFu, 0x6Du) {
        c = across(mix(w1, w4, px + 0.5), w3, py - 2.0 * px, 0.0, size * SQRT_5);
    } else if pm(pattern, 0xBFu, 0x8Fu) || pm(pattern, 0x7Eu, 0x0Eu) {
        let dist = px + 2.0 * py;
        let width = size * SQRT_5;
        if dist > 1.0 + width / 2.0 {
            c = w4;
        } else {
            c = across(corner, w4, dist, 1.0, width);
        }
    } else if pm(pattern, 0x7Eu, 0x2Au) || pm(pattern, 0xEFu, 0xABu) {
        let dist = py + 2.0 * px;
        let width = size * SQRT_5;
        if dist > 1.0 + width / 2.0 {
            c = w4;
        } else {
            c = across(corner, w4, dist, 1.0, width);
        }
    } else if pm(pattern, 0x1Bu, 0x03u) || pm(pattern, 0x4Fu, 0x43u) || pm(pattern, 0x8Bu, 0x83u)
        || pm(pattern, 0x6Bu, 0x43u) {
        c = mix(w4, w3, 0.5 - px);
    } else if pm(pattern, 0x4Bu, 0x09u) || pm(pattern, 0x8Bu, 0x89u) || pm(pattern, 0x1Fu, 0x19u)
        || pm(pattern, 0x3Bu, 0x19u) {
        c = mix(w4, w1, 0.5 - py);
    } else if pm(pattern, 0xFBu, 0x6Au) || pm(pattern, 0x6Fu, 0x6Eu) || pm(pattern, 0x3Fu, 0x3Eu)
        || pm(pattern, 0xFBu, 0xFAu) || pm(pattern, 0xDFu, 0xDEu) || pm(pattern, 0xDFu, 0x1Eu) {
        c = mix(w4, w0, (1.0 - px - py) / 2.0);
    } else if pm(pattern, 0x4Fu, 0x4Bu) || pm(pattern, 0x9Fu, 0x1Bu) || pm(pattern, 0x2Fu, 0x0Bu)
        || pm(pattern, 0xBEu, 0x0Au) || pm(pattern, 0xEEu, 0x0Au) || pm(pattern, 0x7Eu, 0x0Au)
        || pm(pattern, 0xEBu, 0x4Bu) || pm(pattern, 0x3Bu, 0x1Bu) {
        let dist = px + py;
        if dist > 0.5 + size / 2.0 {
            c = w4;
        } else {
            c = across(corner, w4, dist, 0.5, size);
        }
    } else if pm(pattern, 0x0Bu, 0x01u) {
        c = mix(mix(w4, w3, 0.5 - px), mix(w1, mix(w1, w3, 0.5), 0.5 - px), 0.5 - py);
    } else if pm(pattern, 0x0Bu, 0x00u) {
        c = mix(mix(w4, w3, 0.5 - px), mix(w1, w0, 0.5 - px), 0.5 - py);
    } else {
        // The diagonal, decided by sixteen texels.
        var wide = ones(pattern);
        if differ(tx(t + vec2<i32>(-2 * o.x, -2 * o.y)), n4) { wide += 1u; }
        if differ(tx(t + vec2<i32>(-o.x, -2 * o.y)), n4) { wide += 1u; }
        if differ(tx(t + vec2<i32>(0, -2 * o.y)), n4) { wide += 1u; }
        if differ(tx(t + vec2<i32>(o.x, -2 * o.y)), n4) { wide += 1u; }
        if differ(tx(t + vec2<i32>(-2 * o.x, -o.y)), n4) { wide += 1u; }
        if differ(tx(t + vec2<i32>(-2 * o.x, 0)), n4) { wide += 1u; }
        if differ(tx(t + vec2<i32>(-2 * o.x, o.y)), n4) { wide += 1u; }
        let dist = px + py;
        if dist > 0.5 + size / 2.0 || i32(wide) - 7 > 0 {
            c = w4;
        } else {
            c = across(mix(w1, w3, py - px + 0.5), w4, dist, 0.5, size);
        }
    }
    // Back from linear and premultiplied.
    let a = clamp(c.a, 0.0, 1.0);
    if a <= 0.0 {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(pow(clamp(c.rgb / a, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2)), a);
}
