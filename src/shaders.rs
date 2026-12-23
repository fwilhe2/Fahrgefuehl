//! Changes to Bevy's own shaders, made to their source as they load. They
//! are in `changes.wesl`.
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

/// The changes; `RACING_SHADERS=file` takes them from there instead, to try
/// others without building.
const CHANGES: &str = include_str!("changes.wesl");

struct Change<'a> {
    path: &'a str,
    from: &'a str,
    to: &'a str,
}

fn changes(text: &str) -> Vec<Change<'_>> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("\n@@ ") {
        let piece = &rest[start + 4..];
        let parts = piece.split_once('\n').and_then(|(path, piece)| {
            let (from, piece) = piece.split_once("\n====\n")?;
            let (to, piece) = piece.split_once("\n@@\n")?;
            Some((Change { path, from, to }, piece))
        });
        let Some((change, after)) = parts else { break };
        found.push(change);
        rest = after;
    }
    found
}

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
    let own = std::env::var("RACING_SHADERS").ok().and_then(|p| std::fs::read_to_string(p).ok());
    // A shader may be changed in several places.
    let mut ready: Vec<(AssetId<Shader>, &str, Option<String>)> = Vec::new();
    for change in changes(own.as_deref().unwrap_or(CHANGES)) {
        let Some(handle) = server.get_handle::<Shader>(change.path.to_string()) else { return };
        if !ready.iter().any(|r| r.1 == change.path) {
            let Some(shader) = shaders.get(&handle) else { return };
            ready.push((handle.id(), change.path, Some(shader.source.as_str().to_string())));
        }
        let Some((_, path, source)) = ready.iter_mut().find(|r| r.1 == change.path) else { return };
        if !source.as_ref().is_some_and(|s| s.contains(change.from)) {
            warn!("{path} is not the version our changes are for: {:?}", change.from.lines().next());
        }
        *source = source.take().filter(|s| s.contains(change.from)).map(|s| s.replace(change.from, change.to));
    }
    patched.0 = Some(ready.iter().all(|r| r.2.is_some()));
    if patched.0 == Some(false) {
        return;
    }
    for (id, path, source) in ready {
        let _ = shaders.insert(id, Shader::from_wesl(source.unwrap_or_default(), path));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_changes_are_read() {
        let found = changes(CHANGES);
        assert_eq!(found.len(), CHANGES.matches("\n====\n").count());
        assert!(found.iter().all(|c| c.path.starts_with("embedded://bevy_") && c.path.ends_with(".wesl") && !c.from.is_empty()));
    }
}
