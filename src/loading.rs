//! Nothing is drawn until its shaders are compiled, which takes a few
//! seconds the first time: a plain screen with the name until then, and
//! the game waits. The line under the name grows as they get ready.

use bevy::{
    prelude::*,
    render::{ExtractSchedule, MainWorld, RenderApp, render_resource::PipelineCache},
};

use crate::{hud::UI_RED, letters};

/// Whether everything on screen can be drawn; frames in a row it could.
#[derive(Resource, Default)]
pub struct Ready {
    now: bool,
    frames: u32,
    /// How many shaders are ready, of how many asked for so far.
    done: (usize, usize),
    /// When the curtain came down, in real seconds.
    since: f32,
}

#[derive(Component)]
pub struct Curtain;

/// The line under the name, and how far it has come; it never goes back.
#[derive(Component, Default)]
struct Line(f32);

const WIDTH: f32 = 560.0;
/// Then it goes up whatever is missing, s: something may never get ready.
const LONGEST: f32 = 60.0;

pub struct LoadingPlugin;

impl Plugin for LoadingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ready>().add_systems(Startup, hang).add_systems(Update, lift);
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.add_systems(ExtractSchedule, look);
        }
    }
}

fn look(mut main: ResMut<MainWorld>, pipelines: Res<PipelineCache>) {
    if let Some(mut ready) = main.get_resource_mut::<Ready>() {
        let (waiting, all) = (pipelines.waiting_pipelines().count(), pipelines.pipelines().count());
        ready.now = waiting == 0;
        ready.done = (all.saturating_sub(waiting), all);
    }
}

/// Brings the curtain down; it goes up again when all is there.
pub fn hang(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut time: ResMut<Time<Virtual>>, real: Res<Time<Real>>, mut ready: ResMut<Ready>) {
    time.pause();
    *ready = Ready { since: real.elapsed_secs(), ..default() };
    commands
        .spawn((
            Curtain,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: px(12),
                ..default()
            },
            BackgroundColor(Color::srgb(0.035, 0.04, 0.055)),
            GlobalZIndex(100),
        ))
        .with_children(|curtain| {
            curtain.spawn((ImageNode::new(images.add(letters::image("FAHRGEFÜHL"))), Node { width: px(WIDTH), height: px(66), ..default() }));
            curtain.spawn((Node { width: px(WIDTH), height: px(5), ..default() }, BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.10)))).with_children(|whole| {
                whole.spawn((Line::default(), Node { width: px(0), height: percent(100), ..default() }, BackgroundColor(UI_RED)));
            });
        });
}

fn lift(
    mut commands: Commands,
    mut ready: ResMut<Ready>,
    real: Res<Time<Real>>,
    mut time: ResMut<Time<Virtual>>,
    mut curtain: Query<(Entity, &mut BackgroundColor), With<Curtain>>,
    mut line: Query<(&mut Line, &mut Node)>,
    mut left: Local<Option<f32>>,
) {
    let Ok((entity, mut color)) = curtain.single_mut() else {
        *left = None;
        return;
    };
    let hung = real.elapsed_secs() - ready.since;
    // A few frames in a row: what is drawn asks for its shaders only then.
    ready.frames = if ready.now { ready.frames + 1 } else { 0 };
    if left.is_none() && (ready.frames > 12 && hung > 0.5 || hung > LONGEST) {
        *left = Some(0.35);
        time.unpause();
        commands.entity(entity).despawn_related::<Children>();
    }
    if left.is_none() {
        time.pause();
    }
    if let Ok((mut line, mut node)) = line.single_mut() {
        let (done, all) = ready.done;
        line.0 = line.0.max(done as f32 / all.max(1) as f32);
        node.width = px(WIDTH * line.0);
    }
    if let Some(left) = &mut *left {
        *left -= real.delta_secs();
        color.0 = color.0.with_alpha((*left / 0.35).clamp(0.0, 1.0));
        if *left <= 0.0 {
            commands.entity(entity).despawn();
        }
    }
}
