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
const WATER = 10u;
const GOO = 11u;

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

// ---- water

// Water, in whole art pixels of a few flat colours that meet in a chequer. uv counts those pixels: along the lake, and down
// from a mark over it. bounds.y is the surface right here and bounds.w the bed. What moves goes round with the clock.
fn water(p: Pixel) -> vec4f {
    let part = (p.kind >> 8u) & 0xffu;
    let front = part != 0u;
    let turn = f32(p.kind >> 20u) * 0.0015339808;
    let at = floor(p.uv);
    let odd = f32((i32(at.x) + i32(at.y)) & 1) * 0.5;
    let deep = at.y - p.bounds.y;
    // Waves are only felt near the surface. Further down it is as deep as it always was.
    let down = mix(at.y - 64.0, deep, exp(-max(deep, 0.0) * 0.09));
    // Darker and thicker with every step down, and the steps are not quite level.
    let step = clamp((p.bounds.w - 72.0) / 5.5, 8.0, 18.0);
    let band = clamp(floor((down + 1.6 * sin(at.x * 0.045 + turn * 9.0)) / step + odd), 0.0, 5.0) * 0.2;
    let tint = p.colour.rgb;
    let clear = mix(tint, vec3f(0.62, 0.95, 0.98), 0.28);
    let abyss = tint * vec3f(0.32, 0.44, 0.60);
    var c = mix(clear, abyss, band);
    var a = select(mix(0.62, 0.90, band), mix(0.26, 0.46, band), front);

    if !front {
        // Shafts of light lean through it, and wander.
        let q = at.x + at.y * 0.6;
        let beam = sin(q * 0.055 + turn * 6.0) + sin(q * 0.024 - turn * 4.0 + 2.0) + 0.6 * sin(q * 0.13 + turn * 13.0);
        let lit = floor(clamp(beam * 0.9 - 0.4 - deep * 0.018, 0.0, 1.9) + odd);
        c += vec3f(0.07, 0.10, 0.09) * lit;
        if deep < 4.0 {
            // The sky, lying on the far half of the surface.
            c = mix(c, vec3f(0.80, 0.94, 0.95), select(0.5, 0.75, deep < 1.0));
            a = 0.92;
        }
    } else {
        // Rows down from the bed, which the last fourteen of these are under, and from the top of the sand on it.
        var ground = at.y - p.bounds.w + 14.0;
        var under = ground + 2.0 + 1.1 * sin(at.x * 0.107) + 0.7 * sin(at.x * 0.31 + 1.0);
        if part == 2u {
            // Under the banks it runs out.
            let aside = select(at.x - p.bounds.x, p.bounds.z - 1.0 - at.x, p.bounds.x < 1.0);
            under -= aside * 0.9;
            ground += aside * 2.0;
        }
        if under > 0.0 {
            // The bed. Light from the waves plays over it.
            let rough = hash(at);
            if ground > 11.6 + 2.4 * rough {
                return vec4f(0.0);
            }
            let play = sin(at.x * 0.27 + 2.2 * sin(at.x * 0.061 - turn * 11.0) + turn * 15.0) + 0.5 * sin(at.x * 0.13 - turn * 23.0);
            let light = 2.6 - under * 0.34 + select(0.0, 0.8, play > 0.75) - select(0.0, 1.2, rough > 0.95) + odd * 0.9;
            let sand = mix(vec3f(1.00, 0.80, 0.50), tint, 0.10 + 0.16 * band);
            return vec4f(sand * (0.36 + 0.19 * clamp(floor(light), 0.0, 3.0)), 1.0);
        }
        if part == 2u {
            return vec4f(0.0);
        }
        // Glints under the surface, in rows that go their own ways.
        let row = floor((at.y - 62.0) / 3.0);
        if at.y - 62.0 == row * 3.0 {
            let way = select(-1.0, 1.0, (i32(row) & 1) == 0);
            let dash = sin(at.x * (0.11 + 0.013 * row) + way * turn * (17.0 + 3.0 * row) + row * 2.4) + 0.8 * sin(at.x * 0.037 - turn * 7.0 + row * 1.3);
            if dash > 1.12 + row * 0.07 {
                c = vec3f(0.74, 0.97, 0.97);
                a = 0.5;
            }
        }
        if deep < 1.0 {
            c = vec3f(0.92, 1.0, 0.99);
            a = 0.95;
        } else if deep < 2.0 {
            c = mix(clear, vec3f(0.8, 1.0, 1.0), 0.4);
            a = 0.75;
        } else if deep < 3.0 && odd > 0.0 {
            c = clear;
            a = 0.7;
        }
    }
    return vec4f(c * a, a);
}

fn hash(p: vec2f) -> f32 {
    return fract(sin(dot(p, vec2f(12.9898, 78.233))) * 43758.547);
}

// The five colours of moving water, from the dark to the light, with a chequer where two of them meet.
fn tone(tint: vec3f, v: f32, odd: f32) -> vec3f {
    switch i32(clamp(floor(v + odd), 0.0, 4.0)) {
        case 0: { return tint * vec3f(0.50, 0.64, 0.78); }
        case 1: { return tint; }
        case 2: { return mix(tint, vec3f(0.50, 0.92, 0.97), 0.45); }
        case 3: { return mix(tint, vec3f(0.76, 0.97, 1.0), 0.80); }
        default: { return vec3f(0.95, 1.0, 1.0); }
    }
}

// A wave as high as a house, which goes to the right. uv counts art pixels from a mark of 1024: across from the line it kills
// at, and down from its top. bounds.w is 400 below its foot. How solid the colour is says how far its lip has got.
fn tide(p: Pixel) -> vec4f {
    let turn = f32(p.kind >> 20u) * 0.0015339808;
    let at = floor(p.uv);
    let odd = f32((i32(at.x) + i32(at.y)) & 1) * 0.5;
    let high = p.bounds.w - 1424.0;
    let u = at.x - 1023.5;
    let h = high + 1023.5 - at.y;
    let tint = p.colour.rgb;
    let foam = vec3f(0.95, 1.0, 1.0);

    // The lip grows, goes over, and falls.
    let cycle = p.colour.a;
    let fall = smoothstep(0.74, 1.0, cycle);
    let grown = smoothstep(0.0, 0.70, cycle) * (1.0 - fall);
    let hollow = mix(6.0, 16.0, grown);
    let thick = mix(6.0, 13.0, grown);
    let top = high - 9.0 * (1.0 - grown);
    let lean = 3.0 + 3.0 * sin(turn * 22.0);
    let middle = vec2f(hollow + 1.0 + lean, top - hollow - thick);
    if h > top + 12.0 || u > 10.0 && h < middle.y {
        // Nothing of it is ever up here, nor out in front of it under its lip.
        return vec4f(0.0);
    }
    let q = vec2f(u, h) - middle;
    let r = length(q);
    var angle = 0.0;
    if h >= middle.y || u > 0.0 {
        angle = atan2(q.y, -q.x);
        if angle < 0.0 && q.x > 0.0 {
            angle += 6.2831853;
        }
    }
    let reach = mix(2.5, 4.2, grown);

    // Its back falls away to the sea behind it, which has a swell.
    let back = max(middle.x - u, 0.0);
    let far = smoothstep(16.0, 90.0, back);
    let sea = top - 30.0 * (1.0 - exp(-back * back / 2400.0)) + far * (3.0 * sin(back * 0.055 + turn * 31.0) + 1.6 * sin(back * 0.13 - turn * 47.0));
    let sky = sea + far * (4.5 + 1.5 * sin(back * 0.041 - turn * 23.0));
    // Its face is all but upright, right on the line.
    let up = clamp(h / max(middle.y, 1.0), 0.0, 1.0);
    let face = 1.0 - 3.5 * sin(up * 3.1415927) + lean * up * up + (1.0 - up) * (1.1 * sin(h * 0.31 - turn * 97.0) + 1.2 * sin(h * 0.12 - turn * 61.0));

    var inside = false;
    var across = face - u;
    var along = h;
    if h < middle.y {
        inside = u < face && h < sky;
    } else if u <= middle.x {
        inside = r >= hollow && h < sky;
        across = r - hollow;
        along = middle.y + angle * (hollow + 8.0);
    } else {
        let left = thick * (1.0 - 0.86 * smoothstep(1.57, reach, angle));
        inside = r >= hollow && r < hollow + left && angle < reach;
        across = r - hollow;
        along = middle.y + angle * (hollow + 8.0);
        if inside {
            // Foam comes in fingers, which run over the lip. It tears as it falls.
            if fall > 0.0 && sin(angle * 9.0 - turn * 61.0) * sin(r * 0.8 + angle * 4.0) > 1.15 - 1.5 * fall {
                return vec4f(0.0);
            }
            let finger = 0.30 * sin(across * 1.1 + turn * 83.0) + 0.16 * sin(across * 2.3 - turn * 139.0);
            let end = angle + finger - reach + mix(0.5, 0.95, grown);
            if end > 0.12 || end > 0.0 && odd > 0.0 || across > left - 1.6 - 7.0 * (1.0 - smoothstep(1.50, 2.5, angle)) {
                return vec4f(foam, 1.0);
            }
            let streak = sin(along * 0.16 - turn * 152.0 + across * 0.5);
            let c = tone(tint, 1.5 + 0.8 * streak + across * 0.10, odd);
            return vec4f(c * 0.92, 0.92);
        }
    }

    // Foam tumbles at its foot, in heads that roll over each other.
    if h < 26.0 && h > -7.0 && u > -74.0 && u < 2.0 {
        var best = 0.0;
        var lit = 0.0;
        for (var k = 0; k < 7; k++) {
            let n = f32(k);
            if u > 4.0 - 8.5 * n || u < -26.5 - 6.4 * n {
                // However it rolls, this one does not get here.
                continue;
            }
            let spin = turn * (61.0 + 9.0 * n) + n * 2.1;
            let size = (10.5 - 0.9 * n) * (1.0 + 0.16 * sin(spin * 1.3));
            let to = vec2f(-size + 1.0 - n * 8.5 + 2.5 * sin(spin), 4.0 - 0.3 * n + 4.5 * cos(spin));
            let d = vec2f(u, h) - to;
            let near = 1.0 - length(d) / size;
            if near > best {
                best = near;
                // Light from above, and a curl that goes round as it rolls.
                lit = 3.2 + 1.3 * (d.y - d.x * 0.5) / size + 0.7 * sin(length(d) * 1.1 + 2.0 * atan2(d.y, d.x) + spin * 2.0);
            }
        }
        if best > 0.0 {
            return vec4f(tone(tint, clamp(lit, 1.6, 4.9), odd), 1.0);
        }
    }
    if !inside {
        return vec4f(0.0);
    }
    if h < 0.0 {
        // Over the land it has passed, it is only a veil with a ragged edge.
        let edge = across - 5.0 - 3.0 * sin(h * 0.23 + turn * 29.0);
        if edge < 0.0 && (edge < -4.0 || odd > 0.0) {
            return vec4f(0.0);
        }
    }

    // What lies behind is deep water: bands that darken downwards, light in shafts, and the sky on the far half of its surface.
    let deep = sea - h;
    let band = clamp(floor((deep + 2.0 * sin(at.x * 0.037 + turn * 9.0)) / 30.0 + odd), 0.0, 7.0) / 7.0;
    let clear = mix(tint, vec3f(0.62, 0.95, 0.98), 0.28);
    var c = mix(clear, tint * vec3f(0.26, 0.38, 0.54), band);
    let beam = sin((u + h * 0.6) * 0.043 + turn * 6.0) + sin((u + h * 0.6) * 0.019 - turn * 4.0 + 2.0);
    c += vec3f(0.06, 0.09, 0.08) * floor(clamp(beam - 0.5 - deep * 0.010, 0.0, 1.4) + odd);
    var a = mix(0.80, 0.90, band);
    if across > 260.0 && deep > 9.0 && abs(h) > 7.0 {
        // Far behind there is no more to it than that.
        return vec4f(c * a, a);
    }
    // Bubbles rise where it churns.
    let bed = vec2f(u, h - turn * 10.865 * 26.0);
    let cell = floor(bed / vec2f(9.0, 12.0));
    let drop = hash(cell);
    if drop < 0.5 * exp(-max(across, 0.0) / 42.0) && all(floor(bed) == cell * vec2f(9.0, 12.0) + floor(vec2f(drop * 90.0 % 8.0, drop * 530.0 % 11.0))) {
        c = tone(tint, 2.5, odd);
    }

    // Up its face, and round over the hollow, the water runs in streaks.
    let wash = sin(u * 0.19 + turn * 41.0) * sin(u * 0.071 - turn * 23.0);
    let broad = sin(across * 0.118 + along * 0.040 - turn * 33.0 + 1.0 * sin(along * 0.047 - turn * 41.0 + across * 0.02));
    let skin = 1.0 - smoothstep(30.0, 190.0, across + 46.0 * broad);
    if floor(skin * 2.0 + odd) >= 1.0 && h > -3.0 + 3.0 * wash {
        let fine = sin(across * 0.34 + along * 0.083 - turn * 71.0 + 0.8 * sin(along * 0.061 - turn * 52.0));
        let v = 0.15 + 1.35 * up * up + mix(0.95, 0.4, smoothstep(40.0, 130.0, across)) * broad + 0.45 * fine + 0.9 * smoothstep(2.0, 30.0, across);
        c = tone(tint, clamp(v, 0.0, 3.3), odd);
        a = 0.95;
        // What fell from the lip comes down the face.
        let down = fract(cycle - 0.78 + 1.0) / 0.55;
        if down < 1.0 {
            let way = mix(middle.y + 4.0, 12.0, down * (0.4 + 0.6 * down));
            let torn = sin(along * 0.33 + across * 0.21 + turn * 60.0) * sin(across * 0.52 - along * 0.11 + turn * 17.0);
            let much = 1.0 - abs(h - way) / mix(12.0, 34.0, down) - across / 24.0 + 0.7 * torn;
            if much > 0.42 || much > 0.22 && odd > 0.0 {
                c = select(tone(tint, 3.0, odd), foam, much > 0.60);
                a = 1.0;
            }
        }
        if across < 1.5 {
            c = tone(tint, 3.2, odd);
        }
    }
    if abs(h) < 7.0 {
        // Where it meets the land it is all churned up.
        let ripple = sin(u * 0.33 - turn * 53.0) + 0.6 * sin(u * 0.84 + turn * 71.0);
        let much = (1.4 + 1.9 * wash) * exp(-across * across / 26000.0) - abs(h - 1.0 - 1.2 * ripple);
        if much > 0.5 || much > 0.0 && odd > 0.0 {
            c = tone(tint, 3.6 + 0.4 * much, odd);
            a = 1.0;
        }
    }
    if h > sea {
        c = mix(c, vec3f(0.80, 0.94, 0.95), select(0.55, 0.78, h > sky - 1.0));
        a = 0.94;
    } else if deep < 1.0 {
        c = foam;
        a = 1.0;
    } else if deep < 9.0 {
        // The crest is white with foam, which thins out behind it in patches.
        let patchy = 0.5 + 0.5 * sin(back * 0.21 + turn * 33.0) * sin(back * 0.083 - turn * 19.0);
        let many = 9.0 * exp(-back / 46.0) * (0.55 + 0.6 * patchy) + 2.6 * patchy - 0.6;
        if deep < many || deep < many + 1.5 && odd > 0.0 {
            c = foam;
            a = 1.0;
        }
    }
    return vec4f(c * a, a);
}

// What comes before such a wave: its shade, in steps, and spray that the wind drives in streaks. uv counts art pixels of the
// world, bounds.z is where it ends, and bounds.w is 64 below the land. How solid the colour is says how near the wave is.
fn mist(p: Pixel) -> vec4f {
    let turn = f32(p.kind >> 20u) * 0.0015339808;
    let at = floor(p.uv);
    let odd = f32((i32(at.x) + i32(at.y)) & 1) * 0.5;
    let wide = p.bounds.z - p.bounds.x;
    // The front of the wave, or the side of the screen if that is nearer, is so many columns from the far end of this.
    let over = ((p.kind >> 8u) & 0xffu) == 5u;
    let share = select(clamp(1.0 - (p.bounds.z - at.x) * sign(wide) / 210.0, 0.0, 1.0), 0.0, over);
    let near = p.colour.a;
    let gone = (1.0 - share) * (1.0 - share);
    let under = select(at.y - p.bounds.w + 64.0, -1.0, over);

    for (var k = 0; k < 2 && under < 0.0; k++) {
        let n = f32(k);
        let row = at.y + 311.0 * n;
        let lane = hash(vec2f(row, 7.0 + n));
        // Longer and quicker at the top, where the wind is.
        let long = 26.0 + 34.0 * lane;
        let x = at.x * sign(wide) - turn * 10.865 * (150.0 + 190.0 * lane) - 2.0 * sin(at.y * 0.4 + lane * 6.0);
        let far = fract(x / long);
        if far > 0.33 {
            // No streak is as long as that.
            continue;
        }
        let cell = floor(x / long);
        let pick = hash(vec2f(cell, row));
        if pick < near * near * gone * 0.11 && far < 0.10 + 0.22 * hash(vec2f(row, cell)) {
            let c = select(mix(p.colour.rgb, vec3f(0.76, 0.97, 1.0), 0.80), vec3f(0.95, 1.0, 1.0), pick < near * 0.03);
            return vec4f(c, 1.0) * mix(0.55, 0.95, near * (1.0 - share));
        }
    }
    let deep = 1.0 - max(under, 0.0) / 64.0;
    let shade = floor(near * near * gone * deep * 5.0 + odd + 0.25 * sin(at.y * 0.05 + at.x * 0.021 + turn * 13.0)) * 0.085;
    return vec4f(p.colour.rgb * vec3f(0.22, 0.30, 0.46), 1.0) * clamp(shade, 0.0, 0.5);
}

// A toxic pool, in whole art pixels like the water, and as red as it always was. uv counts those pixels from the corner of the
// world. bounds.y is where the surface is, if the first bit of the layer says that this has one.
fn goo(p: Pixel) -> vec4f {
    let open = (p.kind & 0x100u) != 0u;
    let turn = f32(p.kind >> 20u) * 0.0015339808;
    let at = floor(p.uv);
    let odd = f32((i32(at.x) + i32(at.y)) & 1) * 0.5;
    let sunk = at.y - p.bounds.y;
    let deep = select(40.0, sunk, open);
    let skin = vec3f(0.898, 0.090, 0.294);
    let pale = vec3f(1.0, 0.561, 0.651);

    // A dark line, a wet gleam that creeps along under it, and the skin, which is brighter than what is below.
    let gleam = sin(at.x * 0.19 + turn * 9.0) + sin(at.x * 0.071 - turn * 6.0);
    if deep < 1.0 {
        return vec4f(0.102, 0.051, 0.086, 1.0);
    }
    if deep < 2.0 {
        return vec4f(select(pale, vec3f(1.0), gleam > -0.35), 1.0);
    }
    let thick = 4.6 + 1.1 * sin(at.x * 0.13 + turn * 11.0) + 0.8 * sin(at.x * 0.047 - turn * 5.0);
    if deep < thick || deep < thick + 1.0 && odd > 0.0 {
        return vec4f(select(skin, pale, deep < 3.0 && gleam > 0.55), 1.0);
    }

    // Folds in it, that hardly move, and get darker downwards.
    let fold = fract((at.y + 3.4 * sin(at.x * 0.041 + turn * 4.0) + 1.7 * sin(at.x * 0.097 - turn * 7.0) + 1.2 * sin(at.y * 0.11 + turn * 5.0)) / 15.0);
    let dark = fold < 0.24 || (fold < 0.34 || fold > 0.93) && odd > 0.0;
    let down = floor(clamp(sunk / 46.0, 0.0, 1.4) + odd);
    var c = mix(vec3f(0.557, 0.071, 0.220), vec3f(0.478, 0.055, 0.188), f32(dark));
    c *= 1.0 - 0.12 * down;

    // Bubbles on their way up, each column of them at its own pace. In one turn of the clock all are back where they began.
    // None of them crosses from one tile to the next, so none is cut off at the side of a pool.
    let wide = vec2f(16.0, 22.0);
    let column = floor(at.x / wide.x);
    let many = select(16.0, 32.0, hash(vec2f(column, 3.0)) > 0.5);
    let y = at.y + turn * 0.15915494 * many * wide.y;
    let row = floor(y / wide.y);
    let one = vec2f(column, row - floor(row / many) * many);
    let pick = hash(one + 11.0);
    if pick < 0.5 {
        let size = select(select(3.1, 1.2, pick < 0.34), 0.0, pick < 0.2);
        let sway = floor(1.6 * sin(turn * 41.0 + pick * 40.0) + 0.5);
        let middle = floor(vec2f(4.0 + 8.0 * hash(one + 23.0) + sway, 5.0 + 12.0 * hash(one + 37.0)));
        let off = vec2f(at.x - column * wide.x, floor(y - row * wide.y)) - middle;
        let far = length(off);
        // All of it is there or none.
        let whole = sunk - off.y > size + select(0.0, 7.0, open) && at.y - off.y + size + 1.0 < p.bounds.w;
        if whole && abs(far - size) < 0.56 {
            return vec4f(skin, 1.0);
        }
        if whole && far < size && all(off == vec2f(-1.0) * floor(size * 0.5)) {
            return vec4f(pale, 1.0);
        }
    }
    return vec4f(c, 1.0);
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
        case WATER: {
            if layer == 3u {
                return tide(p);
            }
            if layer > 3u {
                return mist(p);
            }
            return water(p);
        }
        case GOO: {
            return goo(p);
        }
        default: {
            return tint;
        }
    }
}
