// What we change in Bevy's shaders, and why: see `shaders.rs`. After a line
// with @@ and a shader's path come the text there is, a line of ====, and the
// text to put in its place; a line of @@ ends it.

// No lists of probes and decals to go through: empty ranges the compiler can
// see are empty. The lamps near a place (headlights, floodlights) by
// themselves: only what they light, no shine.
@@ embedded://bevy_pbr/render/pbr_functions.wesl
    var clusterable_object_index_ranges =
        clustering::unpack_clusterable_object_index_ranges(cluster_index);
====
    let lamps = clustering::unpack_clusterable_object_index_ranges(cluster_index);
    var clusterable_object_index_ranges =
        clustering::ClusterableObjectIndexRanges(0u, 0u, 0u, 0u, 0u, 0u, 0u);
    var sunlit = 1.0;
    for (var i = lamps.first_spot_light_index_offset; i < lamps.first_rect_light_index_offset; i = i + 1u) {
        let lamp = view_bindings::clustered_lights.data[clustering::get_clusterable_object_id(i)];
        let away = lamp.position_radius.xyz - in.world_position.xyz;
        let square = max(dot(away, away), 0.01);
        let toward = away * inverseSqrt(square);
        var beam = vec3<f32>(lamp.light_custom_data.x, 0.0, lamp.light_custom_data.y);
        beam.y = sqrt(max(0.0, 1.0 - dot(beam, beam)));
        if (lamp.flags & mesh_view_types::POINT_LIGHT_FLAGS_SPOT_LIGHT_Y_NEGATIVE) != 0u {
            beam.y = -beam.y;
        }
        let cone = saturate(dot(-beam, toward) * lamp.light_custom_data.z + lamp.light_custom_data.w);
        let reach = square * lamp.color_inverse_square_range.w;
        let fade = saturate(1.0 - reach * reach);
        direct_light += diffuse_color * lamp.color_inverse_square_range.rgb
            * (cone * cone * fade * fade / square * saturate(dot(in.N, toward)) * 0.31831);
    }
@@

// The sun's glint on something that bends away within a pixel (a car's edge
// at a distance, the grain of the road) is there in one frame and gone in the
// next. What bends within a pixel is rougher instead, by as much (Tokuyoshi
// and Kaplanyan 2019); the picture of the surroundings only where it bends a
// lot. On lacquer the glint is a little wider than the sun is.
@@ embedded://bevy_pbr/render/pbr_functions.wesl
    let perceptual_roughness = in.material.perceptual_roughness;
    let roughness = lighting::perceptualRoughnessToRoughness(perceptual_roughness);
    let ior
====
    let bend_x = dpdx(in.N);
    let bend_y = dpdy(in.N);
    let bent = min(0.32 * (dot(bend_x, bend_x) + dot(bend_y, bend_y)), 0.18);
    let very_bent = max(bent - 0.002, 0.0);
    let own_roughness = pow(max(in.material.perceptual_roughness, 0.089), 4.0);
    let perceptual_roughness = sqrt(sqrt(min(own_roughness + very_bent, 1.0)));
    let roughness = sqrt(min(own_roughness + bent, 1.0));
    let ior
@@

@@ embedded://bevy_pbr/render/pbr_functions.wesl
    let clearcoat_perceptual_roughness = in.material.clearcoat_perceptual_roughness;
====
    let clearcoat_perceptual_roughness = sqrt(sqrt(min(pow(in.material.clearcoat_perceptual_roughness, 4.0) + very_bent, 1.0)));
@@

@@ embedded://bevy_pbr/render/pbr_functions.wesl
    let clearcoat_roughness = lighting::perceptualRoughnessToRoughness(clearcoat_perceptual_roughness);
====
    let clearcoat_roughness = sqrt(min(0.0007 + bent, 1.0));
@@

// A deeper lacquer than 4 percent of the surroundings: against a dark road
// and a bright sky that is what paint looks like in a photograph.
@@ embedded://bevy_pbr/light_probe/environment_map.wesl
    let clearcoat_F0 = vec3<f32>(0.04);
====
    let clearcoat_F0 = vec3<f32>(0.075);
@@

// Film's own contrast: darker darks, brighter brights, the middle as it was.
@@ embedded://bevy_core_pipeline/tonemapping.wesl
    // Perceptual post tonemapping grading
====
    let eye = sqrt(saturate(color));
    let film = mix(eye, eye * eye * (3.0 - 2.0 * eye), 0.45);
    color = film * film;
@@

// Shadows by our own maps, see below; where the sun doesn't reach, something
// is near that takes some of the sky away as well.
@@ embedded://bevy_pbr/render/pbr_functions.wesl
            shadow = shadows::fetch_directional_shadow(i, in.world_position, in.world_normal, view_z, in.frag_coord.xy);
            shadow *= in.directional_shadow_factor;
====
            shadow = shadows::sun_shadow(i, in.world_position, in.world_normal, in.frag_coord.xy);
            sunlit = shadow;
@@

@@ embedded://bevy_pbr/render/pbr_functions.wesl
            transmitted_shadow = shadows::fetch_directional_shadow(i, diffuse_transmissive_lobe_world_position, -in.world_normal, view_z, in.frag_coord.xy);
====
            transmitted_shadow = shadow;
@@

@@ embedded://bevy_pbr/render/pbr_functions.wesl
    indirect_light += environment_light.diffuse * diffuse_occlusion;
====
    indirect_light += environment_light.diffuse * diffuse_occlusion * (0.70 + 0.30 * sunlit);
@@

// The haze doesn't look up the sun's shadow a second time, for every pixel
// there is, to darken what one can't see.
@@ embedded://bevy_pbr/render/pbr_functions.wesl
                shadow = shadows::fetch_directional_shadow(i, fragment_world_position_vec4, view_direction_normal, view_z, frag_coord_xy);
====
                shadow = 1.0;
@@

// Lacquer only where the base colour's alpha says so: a car's paint has it,
// its rubber and plastic not.
@@ embedded://bevy_pbr/render/pbr_fragment.wesl
        // Clearcoat roughness
====
        pbr_input.material.clearcoat *= saturate(pbr_input.material.base_color.a);
        // Clearcoat roughness
@@

// The sun's shadow from the first map that has the place in it, mixed into
// the next one near its edge. (Bevy goes by the distance from the camera, and
// its maps have to be several times as wide to cover what is that near.)
@@ embedded://bevy_pbr/render/shadows.wesl
fn get_cascade_index(light_id: u32, view_z: f32) -> u32 {
====
fn sun_shadow(light_id: u32, place: vec4<f32>, normal: vec3<f32>, frag_coord_xy: vec2<f32>) -> f32 {
    let light = &view_bindings::lights.directional_lights[light_id];
    let first = i32((*light).depth_texture_base_index);
    let lifted = place.xyz + (*light).shadow_depth_bias * (*light).direction_to_light.xyz;
    var lit = 0.0;
    var left = 1.0;
    for (var i = 0u; i < (*light).num_cascades && left > 0.0; i = i + 1u) {
        let texel = (*light).cascades[i].texel_size;
        let at = (*light).cascades[i].clip_from_world * vec4(lifted + normal * ((*light).shadow_normal_bias * texel), 1.0);
        let inside = saturate((0.985 - max(abs(at.x), abs(at.y))) * 14.0);
        if inside > 0.0 && at.z > 0.0 && at.z < 1.0 {
            let share = left * inside;
            lit += share * sample_shadow_map(at.xy * vec2(0.5, -0.5) + 0.5, at.z, first + i32(i), frag_coord_xy, texel);
            left -= share;
        }
    }
    return lit + left;
}

fn get_cascade_index(light_id: u32, view_z: f32) -> u32 {
@@

// Soft shadow edges, in the place of the Gaussian filter: a tent three texels
// wide out of four samples instead of nine, each of which the hardware already
// mixes from four texels. In braces: the line it replaces is under an `@if`,
// which counts for one statement only, and is left out at low quality.
@@ embedded://bevy_pbr/render/shadow_sampling.wesl
    return sample_shadow_map_castano_thirteen(light_local, depth, array_index);
====
    {
        let size = vec2<f32>(textureDimensions(view_bindings::directional_shadow_textures));
        let at = light_local * size;
        let corner = floor(at + 0.5);
        let f = at + 0.5 - corner;
        let near = 3.0 - 2.0 * f;
        let far = 1.0 + 2.0 * f;
        let low = (corner - 0.5 + (2.0 - f) / near - 1.0) / size;
        let high = (corner - 0.5 + f / far + 1.0) / size;
        return (near.x * near.y * sample_shadow_map_hardware(low, depth, array_index)
            + far.x * near.y * sample_shadow_map_hardware(vec2<f32>(high.x, low.y), depth, array_index)
            + near.x * far.y * sample_shadow_map_hardware(vec2<f32>(low.x, high.y), depth, array_index)
            + far.x * far.y * sample_shadow_map_hardware(high, depth, array_index)) / 16.0;
    }
@@

// Smoothed by the pictures before (see `settings.rs`), what flies about would
// be a tenth of what it is. It leaves a mark in the alpha where it covers
// something (see `particles.rs`): there the new picture counts. What only adds
// light has no alpha of its own left by then.
@@ embedded://bevy_pbr/render/pbr_functions.wesl
        return vec4<f32>(color.rgb * color.a, 0.0);
====
        @if(LEAVES_A_MARK)
        return vec4<f32>(color.rgb * color.a, color.a);
        @if(!LEAVES_A_MARK)
        return vec4<f32>(color.rgb * color.a, 0.0);
@@

@@ embedded://bevy_anti_alias/taa/taa.wesl
    // Reject history when motion vectors point off screen
====
    current_color_factor = max(current_color_factor, saturate(2.0 - 2.0 * original_color.a));

    // Reject history when motion vectors point off screen
@@

@@ embedded://bevy_anti_alias/taa/taa.wesl
    out.view_target = vec4(current_color, original_color.a);
====
    out.view_target = vec4(current_color, 1.0);
@@

// Smoke that stands in the road or in a car would end there in a hard line: it
// thins out before, over a third of its size (see `particles.rs`).
@@ embedded://bevy_pbr/render/pbr.wesl
@if(VISIBILITY_RANGE_DITHER)
import package::render::pbr_functions::visibility_range_dither;
====
@if(VISIBILITY_RANGE_DITHER)
import package::render::pbr_functions::visibility_range_dither;

@if(THINS_OUT)
import package::prepass::utils::prepass_depth;
@if(THINS_OUT)
import package::render::view_transformations::depth_ndc_to_view_z;
@@

@@ embedded://bevy_pbr/render/pbr.wesl
        out.color = pbr_input.material.base_color;
    }
====
        out.color = pbr_input.material.base_color;
    }

@if(!PREPASS_PIPELINE && THINS_OUT) {
    let size = length(dpdx(in.world_position.xyz)) / max(length(dpdx(in.uv)), 0.000001);
    let room = depth_ndc_to_view_z(in.position.z) - depth_ndc_to_view_z(max(prepass_depth(in.position, 0u), 0.000001));
    out.color.a *= saturate(room / clamp(0.33 * size, 0.005, 0.7));
}
@@
