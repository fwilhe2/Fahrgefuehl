// The sky over the autobahn, where it changes all the time: the same light as
// `radiance` in `sky.rs` gives, with clouds that drift, the sun, the moon and
// the stars, worked out for every pixel. The clouds' noise is one picture.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::view;

struct Heaven {
    // Toward it; how much of its disc is seen.
    sun: vec4<f32>,
    moon: vec4<f32>,
    light: vec4<f32>,
    zenith: vec4<f32>,
    middle: vec4<f32>,
    haze: vec4<f32>,
    haze_sun: vec4<f32>,
    glow: vec4<f32>,
    cloud_lit: vec4<f32>,
    cloud_dark: vec4<f32>,
    // The clouds' drift, how much is clear, and the stars.
    drift: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> heaven: Heaven;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var noise: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var noise_sampler: sampler;

// Noise of a point: red the clouds, green and blue what bends them, alpha
// how much there is here and there. It repeats every 16.
fn at(p: vec2<f32>, level: f32) -> vec4<f32> {
    return textureSampleLevel(noise, noise_sampler, p / 16.0, level);
}

fn cloud(p: vec2<f32>, level: f32) -> f32 {
    let here = at(p, level);
    let q = p + (here.gb - 0.5) * 0.7;
    let cover = heaven.drift.z + 0.16 * (here.a - 0.5);
    let thick = at(q, level).r + 0.07 * (at(q * 13.0, level + 3.7).r - 0.5);
    return smoothstep(cover, cover + 0.24, thick);
}

fn hash(c: vec3<f32>) -> vec3<f32> {
    var p = fract(c * vec3<f32>(0.1031, 0.1030, 0.0973));
    p += dot(p, p.yxz + 33.33);
    return fract((p.xxy + p.yxx) * p.zyx);
}

fn stars(dir: vec3<f32>) -> f32 {
    let grid = dir * 70.0;
    let cell = floor(grid);
    let r = hash(cell);
    // Not at the cell's edge, where it would be cut.
    let star = normalize(cell + 0.25 + 0.5 * r);
    let off = length(dir - star) / 0.0016;
    let bright = step(0.80, r.z) * (0.06 + 0.94 * pow(fract(r.x * 37.0), 9.0));
    return bright * saturate(1.3 - off);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let dir = normalize(in.world_position.xyz - view.world_position.xyz);
    let up = max(dir.y, 0.0);
    let sun = heaven.sun.xyz;
    let toward = max(dot(dir, sun), 0.0);
    let level = normalize(vec3<f32>(dir.x, 0.0, dir.z) + vec3<f32>(0.0, 0.0, 1e-5));
    let sunward = dot(level, normalize(vec3<f32>(sun.x, 0.0, sun.z))) * 0.5 + 0.5;
    let haze = mix(heaven.haze.rgb, heaven.haze_sun.rgb, sunward * sunward * sunward);
    if dir.y < 0.0 {
        return vec4<f32>(haze, 1.0);
    }

    var color = mix(mix(heaven.middle.rgb, heaven.zenith.rgb, smoothstep(0.1, 0.9, up)), haze, exp(-up * 7.5));
    color += heaven.glow.rgb * (0.16 * pow(toward, 6.0) + 0.35 * pow(toward, 48.0) + 1.6 * pow(toward, 700.0));

    // Beyond the clouds.
    let clear_air = smoothstep(0.02, 0.25, up);
    color += vec3<f32>(0.85, 0.92, 1.0) * stars(dir) * heaven.drift.w * clear_air;
    color += heaven.light.rgb * 60.0 * heaven.sun.w * smoothstep(0.99990, 0.99996, dot(dir, sun));
    let moon = heaven.moon.xyz;
    let near_moon = dot(dir, moon);
    if near_moon > 0.99 && heaven.moon.w > 0.0 {
        let side = normalize(cross(moon, vec3<f32>(0.0, 1.0, 0.0)));
        let on = vec2<f32>(dot(dir, side), dot(dir, cross(side, moon))) / 0.0115;
        let face = 0.75 + 0.9 * (at(on * 0.9 + 3.0, 2.0).r - 0.5) - 0.25 * dot(on, on);
        let disc = smoothstep(1.0, 0.86, length(on));
        color = mix(color, vec3<f32>(1.0, 0.96, 0.88) * face * 1.7, disc * heaven.moon.w);
        color += vec3<f32>(0.5, 0.6, 0.8) * 0.05 * pow(near_moon, 9000.0) * heaven.moon.w;
    }

    if up > 0.015 {
        let p = dir.xz / (up + 0.09) * 1.15 + vec2<f32>(3.1, 8.4) + heaven.drift.xy;
        // Far away the noise is finer than the pixels.
        let level = clamp(log2(0.10 / (up * up + 0.012)) - 1.5, 0.0, 6.0);
        let density = cloud(p, level);
        if density > 0.0 {
            let step = normalize(sun.xz) * 0.11;
            let shade = (0.55 * cloud(p + step, level) + 0.45 * cloud(p + step * 2.4, level)) * sqrt(density);
            let lit = heaven.cloud_lit.rgb * (1.0 + 0.9 * pow(toward, 10.0));
            let body = mix(lit, heaven.cloud_dark.rgb, min(shade * 0.95, 1.0));
            let near = smoothstep(0.015, 0.22, up);
            color = mix(color, mix(haze, body, near), density * 0.94 * (0.25 + 0.75 * near));
        }
    }
    return vec4<f32>(color, 1.0);
}
