//! Changes to Bevy's own shaders, made to their source as they load.
//!
//! Bevy lights every surface with code for all the kinds of light there are:
//! point, spot and area lights, decals, reflection probes. This game has a
//! sun, a sky and one car's headlights. With all that in, the shaders are so
//! long that Intel's driver runs out of registers and spills them to memory,
//! and there the graphics chip hangs after a few seconds and takes the game
//! with it ("DeviceLost"; seen on UHD 620 and Iris Xe with Mesa 26.3).
//! Without it they are half as long, don't spill, don't hang, and are
//! quicker on every card.

use bevy::{asset::io::embedded::EmbeddedAssetRegistry, prelude::*, shader::Shader};

/// Whether the changes are in place; nothing until that is known.
#[derive(Resource, Default)]
pub struct Patched(pub Option<bool>);

struct Change {
    path: &'static str,
    from: &'static str,
    to: &'static str,
}

const CHANGES: [Change; 2] = [
    // No lists of lights, probes and decals to go through: empty ranges the
    // compiler can see are empty. The headlights, the first two lights there
    // are, by themselves: only what they light, no shine.
    Change {
        path: "embedded://bevy_pbr/render/pbr_functions.wesl",
        from: "var clusterable_object_index_ranges =
        clustering::unpack_clusterable_object_index_ranges(cluster_index);",
        to: "var clusterable_object_index_ranges =
        clustering::ClusterableObjectIndexRanges(0u, 0u, 0u, 0u, 0u, 0u, 0u);
    for (var i = 0u; i < 2u; i = i + 1u) {
        let lamp = view_bindings::clustered_lights.data[i];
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
    }",
    },
    // Soft shadow edges, in the place of the Gaussian filter: a tent three
    // texels wide out of four samples instead of nine, each of which the
    // hardware already mixes from four texels.
    Change {
        path: "embedded://bevy_pbr/render/shadow_sampling.wesl",
        from: "return sample_shadow_map_castano_thirteen(light_local, depth, array_index);",
        to: "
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
        + far.x * far.y * sample_shadow_map_hardware(high, depth, array_index)) / 16.0;",
    },
];

pub struct ShadersPlugin;

impl Plugin for ShadersPlugin {
    fn build(&self, app: &mut App) {
        // Our own version of the motion blur, loaded in place of Bevy's.
        let path = std::path::Path::new("bevy_post_process/motion_blur/motion_blur.wesl");
        app.world().resource::<EmbeddedAssetRegistry>().insert_asset(path.into(), path, include_bytes!("motion_blur.wesl"));
        app.init_resource::<Patched>().add_systems(PreUpdate, patch);
    }
}

fn patch(mut patched: ResMut<Patched>, server: Res<AssetServer>, mut shaders: ResMut<Assets<Shader>>) {
    if patched.0.is_some() {
        return;
    }
    let mut ready = Vec::new();
    for change in &CHANGES {
        let Some(handle) = server.get_handle::<Shader>(change.path) else { return };
        let Some(shader) = shaders.get(&handle) else { return };
        let source = shader.source.as_str();
        let found = source.contains(change.from);
        ready.push((handle.id(), change.path, found.then(|| source.replace(change.from, change.to))));
    }
    for (id, path, source) in &mut ready {
        match source.take() {
            Some(source) => {
                let _ = shaders.insert(*id, Shader::from_wesl(source, *path));
            }
            None => {
                warn!("{path} is not the version our changes are for: it stays as it is");
                patched.0 = Some(false);
            }
        }
    }
    patched.0.get_or_insert(true);
}
