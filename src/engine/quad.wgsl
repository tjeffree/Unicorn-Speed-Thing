// Everything on screen is one of these quads. Colours are blended as they are stored (sRGB), the
// way the art was made to be seen.

struct View {
    // Half the size of the virtual screen, in virtual pixels.
    half_size: vec2f,
    camera: vec2f,
    zoom: f32,
    sepia: f32,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var smooth_sampler: sampler;
@group(0) @binding(2) var sprites: texture_2d_array<f32>;
@group(0) @binding(3) var masks: texture_2d_array<f32>;
@group(0) @binding(4) var glyphs: texture_2d<f32>;

struct Quad {
    @location(0) centre: vec2f,
    @location(1) right: vec2f,
    @location(2) down: vec2f,
    @location(3) uv: vec4u,
    @location(4) colour: vec4f,
    // Bits 0-7 what to draw, 8-15 which layer, 16 set when placed in the world, 17 when part of it but
    // placed on the screen, 18 when it keeps its colours in a photograph.
    @location(5) kind: u32,
}

struct Pixel {
    @builtin(position) at: vec4f,
    // Texels for pictures, -1 to 1 for shapes.
    @location(0) uv: vec2f,
    @location(1) local: vec2f,
    @location(2) colour: vec4f,
    @location(3) @interpolate(flat) bounds: vec4f,
    @location(4) @interpolate(flat) kind: u32,
}

const SOLID = 0u;
const SPRITE = 1u;
const MASK = 2u;
const GLYPH = 3u;
const WHITE = 4u;
const RING = 5u;
const DISC = 6u;
const FRAME = 7u;
const STROKE = 8u;
const RAINBOW = 9u;

@vertex
fn vs(@builtin(vertex_index) i: u32, q: Quad) -> Pixel {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
    let box = vec4f(q.uv);
    var p = q.centre + q.right * corner.x + q.down * corner.y;
    if (q.kind & 0x10000u) != 0u {
        p = (p - view.camera) * view.zoom;
    }
    var out: Pixel;
    out.at = vec4f(p.x / view.half_size.x - 1.0, 1.0 - p.y / view.half_size.y, 0.0, 1.0);
    out.uv = mix(box.xy, box.zw, corner * 0.5 + 0.5);
    out.local = corner;
    out.colour = q.colour;
    out.bounds = box;
    out.kind = q.kind;
    return out;
}

// Pixel art at any scale: crisp blocks with edges one screen pixel soft, so nothing shimmers when it
// moves by less than a pixel.
fn crisp(uv: vec2f, wide: vec2f, bounds: vec4f) -> vec2f {
    let seam = floor(uv + 0.5);
    let t = seam + clamp((uv - seam) / max(wide, vec2f(1e-5)), vec2f(-0.5), vec2f(0.5));
    return clamp(t, bounds.xy + 0.5, bounds.zw - 0.5);
}

// A picture drawn much smaller than life: the average of what each screen pixel covers, or it would
// sparkle as it moved.
fn shrunk(uv: vec2f, across: vec2f, along: vec2f, bounds: vec4f, layer: u32, mask: bool) -> vec4f {
    var sum = vec4f(0.0);
    for (var i = 0u; i < 16u; i++) {
        let at = (vec2f(f32(i & 3u), f32(i >> 2u)) - 1.5) * 0.25;
        let t = clamp(uv + across * at.x + along * at.y, bounds.xy + 0.5, bounds.zw - 0.5);
        if mask {
            sum += vec4f(textureSampleLevel(masks, smooth_sampler, t / vec2f(textureDimensions(masks)), layer, 0.0).r);
        } else {
            sum += textureSampleLevel(sprites, smooth_sampler, t / vec2f(textureDimensions(sprites)), layer, 0.0);
        }
    }
    return sum / 16.0;
}

fn band(i: f32) -> vec3f {
    switch u32(clamp(i, 0.0, 5.0)) {
        case 0u: { return vec3f(0.98, 0.30, 0.36); }
        case 1u: { return vec3f(1.00, 0.62, 0.25); }
        case 2u: { return vec3f(1.00, 0.90, 0.36); }
        case 3u: { return vec3f(0.42, 0.88, 0.45); }
        case 4u: { return vec3f(0.34, 0.72, 1.00); }
        default: { return vec3f(0.72, 0.48, 1.00); }
    }
}

@fragment
fn fs(p: Pixel) -> @location(0) vec4f {
    let c = paint(p);
    if view.sepia <= 0.0 || (p.kind & 0x30000u) == 0u || (p.kind & 0x40000u) != 0u {
        return c;
    }
    // An old photograph: one brown ink, with a little more bite. Colours here are already multiplied
    // by how solid they are, so that is allowed for.
    let grey = dot(c.rgb, vec3f(0.30, 0.59, 0.11)) / max(c.a, 1e-4);
    let inked = clamp((grey - 0.5) * 1.25 + 0.5, 0.0, 1.0);
    return vec4f(mix(c.rgb, mix(vec3f(0.09, 0.07, 0.05), vec3f(1.00, 0.94, 0.80), inked) * c.a, view.sepia), c.a);
}

fn paint(p: Pixel) -> vec4f {
    let wide = fwidth(p.uv);
    let soft = fwidth(p.local);
    let layer = (p.kind >> 8u) & 0xffu;
    let tint = vec4f(p.colour.rgb * p.colour.a, p.colour.a);
    let across = dpdx(p.uv);
    let along = dpdy(p.uv);
    // Nothing is drawn this small in play, only when a whole run is looked at from far away.
    // A pixel of the art is two by two of a picture, unless that is a fine one.
    let small = max(wide.x, wide.y) > select(2.0, 1.0, (p.kind & 0x80000u) != 0u);
    switch p.kind & 0xffu {
        case SPRITE: {
            if small {
                return shrunk(p.uv, across, along, p.bounds, layer, false) * tint;
            }
            let t = crisp(p.uv, wide, p.bounds) / vec2f(textureDimensions(sprites));
            return textureSampleLevel(sprites, smooth_sampler, t, layer, 0.0) * tint;
        }
        case MASK: {
            if small {
                return shrunk(p.uv, across, along, p.bounds, layer, true) * tint;
            }
            let t = crisp(p.uv, wide, p.bounds) / vec2f(textureDimensions(masks));
            return textureSampleLevel(masks, smooth_sampler, t, layer, 0.0).r * tint;
        }
        case GLYPH: {
            return textureSampleLevel(glyphs, smooth_sampler, p.uv / vec2f(textureDimensions(glyphs)), 0.0).r * tint;
        }
        case WHITE: {
            let t = crisp(p.uv, wide, p.bounds) / vec2f(textureDimensions(sprites));
            return textureSampleLevel(sprites, smooth_sampler, t, layer, 0.0).a * tint;
        }
        case RING: {
            // A ring that runs down. bounds.x is how much is left, out of 65535.
            let left = p.bounds.x / 65535.0;
            let r = length(p.local);
            let ring = smoothstep(0.79, 0.81, r) * (1.0 - smoothstep(0.99, 1.01, r));
            let turn = fract((atan2(p.local.y, p.local.x) + 3.14159265) / 6.2831853 - 0.75);
            let arc = 1.0 - smoothstep(left, left + 0.06, turn);
            return tint * ring * mix(0.18, 1.0, arc);
        }
        case DISC: {
            let r = length(p.local);
            return tint * (1.0 - smoothstep(1.0 - soft.x, 1.0, r));
        }
        case FRAME: {
            // A rounded outline. bounds: half width, half height, corner radius, thickness.
            let d = abs(p.local * p.bounds.xy) - p.bounds.xy + p.bounds.z;
            let edge = length(max(d, vec2f(0.0))) + min(max(d.x, d.y), 0.0) - p.bounds.z;
            let px = soft.x * p.bounds.x;
            let outer = 1.0 - smoothstep(-px, 0.0, edge);
            let inner = 1.0 - smoothstep(-px, 0.0, edge + p.bounds.w);
            return tint * (outer - inner);
        }
        case STROKE: {
            return tint * (1.0 - smoothstep(1.0 - soft.y, 1.0, abs(p.local.y)));
        }
        case RAINBOW: {
            let at = (p.local.y * 0.5 + 0.5) * 6.0;
            let seam = floor(at + 0.5);
            let blend = clamp((at - seam) / max(soft.y * 3.0, 1e-5) + 0.5, 0.0, 1.0);
            let edge = 1.0 - smoothstep(1.0 - soft.y, 1.0, abs(p.local.y));
            return vec4f(mix(band(seam - 1.0), band(seam), blend), 1.0) * tint * edge;
        }
        default: {
            return tint;
        }
    }
}
