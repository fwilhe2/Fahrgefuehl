//! Speed, gear and revs, and a line of help.

use bevy::prelude::*;

use crate::{car::CarState, controls::{Controls, Player}};

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).add_systems(Update, update);
    }
}

#[derive(Component)]
struct Gauge;

fn setup(mut commands: Commands) {
    let shadow = TextShadow { offset: Vec2::splat(1.5), color: Color::srgba(0.0, 0.0, 0.0, 0.6) };
    commands.spawn((
        Text::new(""),
        TextFont { font_size: FontSize::Px(28.0), ..default() },
        TextColor(Color::WHITE),
        TextLayout::justify(Justify::Right),
        shadow,
        Node { position_type: PositionType::Absolute, bottom: px(16), right: px(20), ..default() },
        Gauge,
    ));
    commands.spawn((
        Text::new("W/S or triggers: drive/brake (S at a stop: reverse)   A/D or stick: steer   Space or A: handbrake   R or Y: reset\nC: camera   G: forces   F1: tuning   F2: telemetry"),
        TextFont { font_size: FontSize::Px(13.0), ..default() },
        TextColor(Color::srgba(1.0, 1.0, 1.0, 0.8)),
        shadow,
        Node { position_type: PositionType::Absolute, bottom: px(12), left: px(16), ..default() },
    ));
}

fn update(car: Single<&CarState, With<Player>>, controls: Res<Controls>, mut gauge: Single<&mut Text, With<Gauge>>) {
    let gear = match car.gear {
        g if g < 0 => "R".to_string(),
        g => g.to_string(),
    };
    let device = if controls.gamepad { "gamepad" } else { "keyboard" };
    gauge.0 = format!(
        "{:.0} km/h\n{gear}   {:>4.0} rpm\n{:+.1} g lat  {:+.1} g long\n{device}",
        car.speed.abs() * 3.6,
        car.rpm,
        car.accel.y,
        car.accel.x,
    );
}
