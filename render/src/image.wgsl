// SPDX-License-Identifier: MIT
// A picture (the settings menu) over the game's place in the target, blended by its alpha, texel for
// texel (nearest).

struct Place {
    // The rectangle in clip space: left, top, right, bottom.
    rect: vec4<f32>,
    // The picture's size in texels.
    size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> place: Place;
@group(0) @binding(1) var picture: texture_2d<f32>;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) v: u32) -> Out {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[v];
    var o: Out;
    o.pos = vec4<f32>(mix(place.rect.x, place.rect.z, c.x), mix(place.rect.y, place.rect.w, c.y), 0.0, 1.0);
    o.uv = c * place.size;
    return o;
}

@fragment
fn fs(o: Out) -> @location(0) vec4<f32> {
    let t = vec2<i32>(min(floor(o.uv), place.size - vec2<f32>(1.0, 1.0)));
    return textureLoad(picture, t, 0);
}
