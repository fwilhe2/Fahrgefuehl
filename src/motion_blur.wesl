// Bevy's motion blur (bevy_post_process 0.20, MIT or Apache-2.0), changed so
// that what the camera follows is never smeared into what rushes by behind it:
// the car stays sharp and its colour stays off the road. It also doesn't
// flicker: the dither is the same every frame, and the shutter is open for the
// same time whether the frame took long or not. Bevy's blurs by a share of the
// frame, so that every uneven frame made the streaks, and the edges of the
// cars' shadows on the road, longer or shorter.
import bevy_pbr::render::utils;
import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import bevy_render::globals::Globals;

@if(MULTISAMPLED) {
@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var motion_vectors: texture_multisampled_2d<f32>;
@group(0) @binding(2) var depth: texture_multisampled_2d<f32>;
}
@else {
@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var motion_vectors: texture_2d<f32>;
@group(0) @binding(2) var depth: texture_2d<f32>;
}
@group(0) @binding(3) var texture_sampler: sampler;
struct MotionBlur {
    shutter_angle: f32,
    samples: u32,
@if(SIXTEEN_BYTE_ALIGNMENT)
    _webgl2_padding: vec2<f32>
}
@group(0) @binding(4) var<uniform> settings: MotionBlur;
@group(0) @binding(5) var<uniform> globals: Globals;

// The nearest thing in a pixel (greater is nearer): the depth, and which of
// the pixel's samples it is. An edge smoothed by multisampling so counts as
// the object in front, and stays smooth.
struct Nearest { depth: f32, index: i32 }

fn nearest(at: vec2<i32>) -> Nearest {
    var found = Nearest(textureLoad(depth, at, 0).x, 0);
@if(MULTISAMPLED) {
    for (var i = 1; i < 4; i++) {
        let d = textureLoad(depth, at, i).x;
        if d > found.depth { found = Nearest(d, i); }
    }
}
    return found;
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(screen_texture));
    let here = vec2<i32>(in.uv * size);
    let base = textureLoad(screen_texture, here, 0);
    let front = nearest(here);
    let motion = textureLoad(motion_vectors, here, front.index).rg;
    // The share of this frame that is the share wanted of a sixtieth second.
    let shutter = settings.shutter_angle * min(2.0, 1.0 / (60.0 * max(globals.delta_time, 0.001)));
    let pixels = length(motion * size) * shutter;
    if pixels < 1.0 {
        return base;
    }
    // At most this long a streak, however slow the frame.
    let exposure = shutter * motion * min(1.0, 0.04 * size.x / pixels);
    let n = i32(settings.samples);
    let dither = utils::interleaved_gradient_noise(vec2<f32>(here), 0u);
    // The point itself always counts, so there is always something.
    var sum = base;
    var weight = 1.0;
    for (var i = -n; i < n; i++) {
        let uv = in.uv + 0.5 * exposure * (f32(i) + dither) / f32(n);
        if any(uv < vec2(0.0)) || any(uv > vec2(1.0)) {
            continue;
        }
        // Something in front that the camera follows: leave it out.
        let at = vec2<i32>(uv * size);
        let other = nearest(at);
        if other.depth > front.depth && length(textureLoad(motion_vectors, at, other.index).rg) < 0.6 * length(motion) {
            continue;
        }
        sum += textureSampleLevel(screen_texture, texture_sampler, uv, 0.0);
        weight += 1.0;
    }
    return sum / weight;
}
