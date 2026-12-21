//! Speed, gear and revs, and a line of help.

use bevy::prelude::*;

use crate::{
    car::CarState,
    circuit::{LapTimer, clock},
    controls::{Bot, Controls, Player},
    replay::Tape,
};

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).add_systems(Update, (update, laps));
    }
}

#[derive(Component)]
struct Gauge;

#[derive(Component)]
struct Laps;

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
        Text::new(""),
        TextFont { font_size: FontSize::Px(24.0), ..default() },
        TextColor(Color::WHITE),
        TextLayout::justify(Justify::Center),
        shadow,
        Node { position_type: PositionType::Absolute, top: px(12), width: percent(100), justify_content: JustifyContent::Center, ..default() },
        Laps,
    ));
    commands.spawn((
        Text::new("W/S or triggers: drive/brake (S at a stop: reverse)   A/D or stick: steer   Space or A: handbrake   R or Y: reset\nC: camera   G: forces   F1: tuning   F2: telemetry   T: circuit / proving ground   B: bot drives   F5: record   F6: replay   M: mute"),
        TextFont { font_size: FontSize::Px(13.0), ..default() },
        TextColor(Color::srgba(1.0, 1.0, 1.0, 0.8)),
        shadow,
        Node { position_type: PositionType::Absolute, bottom: px(12), left: px(16), ..default() },
    ));
}

fn laps(car: Single<&LapTimer, With<Player>>, bot: Res<Bot>, tape: Res<Tape>, mut text: Single<&mut Text, With<Laps>>) {
    let timer = *car;
    let mut lines = Vec::new();
    if timer.at.is_some() {
        let running = timer.running().map_or("-:--.---".into(), clock);
        lines.push(format!("lap {}   {running}", timer.laps + 1));
        let mut times = Vec::new();
        if let Some(last) = timer.last {
            times.push(format!("last {}", clock(last)));
        }
        if let Some(best) = timer.best {
            times.push(format!("best {}", clock(best)));
        }
        if !times.is_empty() {
            lines.push(times.join("   "));
        }
        // A sector's time and the change on the best, for 3 s after its line.
        if let Some((k, time, delta, at)) = timer.split
            && timer.now - at < 3.0
        {
            let delta = delta.map_or(String::new(), |d| format!("  ({d:+.2})"));
            lines.push(format!("sector {}  {time:.2}{delta}", k + 1));
        }
    }
    if bot.0 {
        lines.push("bot driving (B)".into());
    }
    if tape.recording.is_some() {
        lines.push("recording (F5 to stop)".into());
    }
    if let Some((recording, step)) = &tape.playing {
        lines.push(format!("replay {:.1} / {:.1} s", *step as f64 / recording.hz, recording.steps as f64 / recording.hz));
    }
    text.0 = lines.join("\n");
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
