//! The places there are to drive in, and changing from one to another:
//! what stood in the last one goes, what the next one has is built.
//!
//! What a place is made of is spawned by the systems in the [`Build`]
//! schedule, each running only where it belongs. Everything they put in the
//! world is marked as [`Part`] of the place and goes with it.

use bevy::{ecs::{entity::EntityHashSet, schedule::ScheduleLabel}, prelude::*};

use crate::{
    circuit::{self, Circuit},
    scenery::Flats,
    track,
    tracks::TRACKS,
};

#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    /// One of [`TRACKS`].
    Track(usize),
    Playground,
    Stadium,
    Autobahn,
}

impl Level {
    /// By name, for `RACING_LEVEL`.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "playground" => Some(Level::Playground),
            "stadium" => Some(Level::Stadium),
            "autobahn" => Some(Level::Autobahn),
            _ => TRACKS.iter().position(|t| t.key == name).map(Level::Track),
        }
    }

    pub fn is_track(self) -> bool {
        matches!(self, Level::Track(_))
    }

    /// Where the car can jump.
    pub fn jumps(self) -> bool {
        matches!(self, Level::Playground | Level::Stadium)
    }

    /// Where a car starts.
    pub fn start(self, circuit: Option<&Circuit>) -> Transform {
        match self {
            Level::Track(_) => circuit.map_or(Transform::from_xyz(0.0, 0.8, 0.0), Circuit::grid),
            Level::Playground => crate::playground::START,
            Level::Stadium => crate::stadium::START,
            // Depends on where along it one begins: see there.
            Level::Autobahn => Transform::IDENTITY,
        }
    }
}

/// Builds the place that is [`Level`] now.
#[derive(ScheduleLabel, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Build;

/// Belongs to the place it is in, and goes when that does.
#[derive(Component, Default)]
pub struct Part;

pub struct LevelPlugin;

impl Plugin for LevelPlugin {
    fn build(&self, app: &mut App) {
        app.init_schedule(Build);
    }
}

pub fn at(level: Level) -> impl Fn(Option<Res<Level>>) -> bool + Clone {
    move |now| now.is_some_and(|now| *now == level)
}

/// Goes to a place. Nothing happens if it is there already, unless `anew`.
pub fn load(world: &mut World, level: Level, anew: bool) {
    if !anew && world.get_resource::<Level>() == Some(&level) {
        return;
    }
    let parts: Vec<Entity> = world.query_filtered::<Entity, With<Part>>().iter(world).collect();
    for entity in parts {
        // It may have gone with another.
        if let Ok(entity) = world.get_entity_mut(entity) {
            entity.despawn();
        }
    }
    world.remove_resource::<Circuit>();
    world.remove_resource::<Flats>();
    world.remove_resource::<crate::autobahn::Road>();
    crate::juice::wipe(world);

    let before: EntityHashSet = roots(world).collect();
    world.insert_resource(level);
    match level {
        Level::Track(k) => {
            let circuit = Circuit::of(&TRACKS[k]);
            let home = k == 0;
            track::spawn_ground(&mut world.commands(), home);
            if home {
                track::spawn_features(&mut world.commands());
            }
            circuit::spawn_circuit(&mut world.commands(), &circuit);
            world.insert_resource(Flats::new(&circuit));
            world.insert_resource(circuit);
        }
        Level::Playground => {
            track::spawn_ground(&mut world.commands(), true);
            world.insert_resource(Flats::pad(crate::playground::PAD));
        }
        Level::Stadium => {
            track::spawn_ground(&mut world.commands(), true);
            world.insert_resource(Flats::pad(crate::stadium::PAD));
        }
        Level::Autobahn => {}
    }
    world.flush();
    world.run_schedule(Build);
    world.flush();
    let new: Vec<Entity> = roots(world).filter(|e| !before.contains(e)).collect();
    for entity in new {
        world.entity_mut(entity).insert(Part);
    }
}

fn roots(world: &mut World) -> impl Iterator<Item = Entity> {
    world.query_filtered::<Entity, (With<Transform>, Without<ChildOf>)>().iter(world).collect::<Vec<_>>().into_iter()
}
