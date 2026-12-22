//! The tuning panel (F1): every number in `CarSpec` as a slider, presets
//! saved as RON in `presets/`; and telemetry (F2): the last ten seconds
//! of what the car did.

use std::{collections::VecDeque, ops::RangeInclusive, path::PathBuf};

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};

use crate::{
    car::{CarInput, CarSpec, CarState, PHYSICS_HZ},
    controls::{InputTuning, Player},
    view::ViewSettings,
};

pub const PRESET_DIR: &str = "presets";
/// Telemetry samples per second, and how many seconds are kept.
const SAMPLE_HZ: f32 = 60.0;
const HISTORY: f32 = 10.0;

pub struct TuningPlugin;

impl Plugin for TuningPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(EguiPlugin::default())
            .insert_resource(Panels {
                tuning: std::env::var_os("RACING_PANEL").is_some(),
                telemetry: std::env::var_os("RACING_PANEL").is_some(),
                preset_name: "my-preset".into(),
                message: String::new(),
            })
            .init_resource::<Telemetry>()
            .add_systems(Update, toggle)
            .add_systems(FixedPostUpdate, record)
            .add_systems(EguiPrimaryContextPass, (tuning_panel, telemetry_panel));
    }
}

#[derive(Resource)]
struct Panels {
    tuning: bool,
    telemetry: bool,
    preset_name: String,
    message: String,
}

#[derive(Clone, Copy, Default)]
struct Sample {
    speed: f32,
    rpm: f32,
    gear: f32,
    throttle: f32,
    brake: f32,
    steer: f32,
    slip_front: f32,
    slip_rear: f32,
    body_slip: f32,
    yaw: f32,
    yaw_target: f32,
    lat_g: f32,
    long_g: f32,
    loads: [f32; 4],
    usage: [f32; 4],
}

#[derive(Resource, Default)]
struct Telemetry {
    samples: VecDeque<Sample>,
    clock: f32,
}

fn toggle(keys: Res<ButtonInput<KeyCode>>, mut panels: ResMut<Panels>) {
    if keys.just_pressed(KeyCode::F1) {
        panels.tuning = !panels.tuning;
    }
    if keys.just_pressed(KeyCode::F2) {
        panels.telemetry = !panels.telemetry;
    }
}

fn record(car: Single<(&CarState, &CarInput), With<Player>>, mut telemetry: ResMut<Telemetry>) {
    telemetry.clock += 1.0 / PHYSICS_HZ as f32;
    if telemetry.clock < 1.0 / SAMPLE_HZ {
        return;
    }
    telemetry.clock = 0.0;
    let (state, input) = *car;
    let w = &state.wheels;
    let slip = |a: usize, b: usize| (w[a].slip_angle + w[b].slip_angle).to_degrees() * 0.5;
    telemetry.samples.push_back(Sample {
        speed: state.speed * 3.6,
        rpm: state.rpm,
        gear: state.gear as f32,
        throttle: state.throttle,
        brake: state.brake,
        steer: input.steer,
        slip_front: slip(0, 1),
        slip_rear: slip(2, 3),
        body_slip: state.body_slip.to_degrees(),
        yaw: state.yaw_rate.to_degrees(),
        yaw_target: state.yaw_target.to_degrees(),
        lat_g: state.accel.y,
        long_g: state.accel.x,
        loads: w.map(|w| w.load),
        usage: w.map(|w| w.usage),
    });
    while telemetry.samples.len() > (SAMPLE_HZ * HISTORY) as usize {
        telemetry.samples.pop_front();
    }
}

fn slider(ui: &mut egui::Ui, value: &mut f32, range: RangeInclusive<f32>, label: &str) {
    ui.add(egui::Slider::new(value, range).text(label));
}

fn presets() -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(PRESET_DIR)
        .map(|dir| dir.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|e| e == "ron")).collect())
        .unwrap_or_default();
    files.sort();
    files
}

pub fn load_preset(path: &std::path::Path) -> Result<CarSpec, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    ron::from_str(&text).map_err(|e| e.to_string())
}

fn save_preset(name: &str, spec: &CarSpec) -> Result<PathBuf, String> {
    std::fs::create_dir_all(PRESET_DIR).map_err(|e| e.to_string())?;
    let clean: String = name.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
    if clean.is_empty() {
        return Err("give the preset a name".into());
    }
    let path = PathBuf::from(PRESET_DIR).join(format!("{clean}.ron"));
    let text = ron::ser::to_string_pretty(spec, ron::ser::PrettyConfig::default()).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

fn tuning_panel(
    mut contexts: EguiContexts,
    mut panels: ResMut<Panels>,
    mut spec: Single<&mut CarSpec, With<Player>>,
    mut input: ResMut<InputTuning>,
    mut view: ResMut<ViewSettings>,
    mut sound: ResMut<crate::sound::SoundSettings>,
) -> Result {
    if !panels.tuning {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    // Edit a copy so the spec only counts as changed when a value did.
    let mut s = (**spec).clone();
    egui::Window::new("Tuning").default_pos([10.0, 10.0]).default_width(330.0).default_height(700.0).show(ctx, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading("Tuning");
            ui.horizontal_wrapped(|ui| {
                for path in presets() {
                    let name = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
                    if ui.button(&name).clicked() {
                        match load_preset(&path) {
                            Ok(loaded) => {
                                s = loaded;
                                panels.message = format!("loaded {name}");
                            }
                            Err(e) => panels.message = e,
                        }
                    }
                }
                if ui.button("defaults").clicked() {
                    s = CarSpec::default();
                    panels.message = "defaults".into();
                }
            });
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut panels.preset_name);
                if ui.button("save").clicked() {
                    panels.message = match save_preset(&panels.preset_name, &s) {
                        Ok(path) => format!("saved {}", path.display()),
                        Err(e) => e,
                    };
                }
            });
            if !panels.message.is_empty() {
                ui.label(&panels.message);
            }

            egui::CollapsingHeader::new("Arcade layer").default_open(true).show(ui, |ui| {
                slider(ui, &mut s.steer_lock_deg, 10.0..=45.0, "steer lock slow (°)");
                slider(ui, &mut s.steer_half_speed, 5.0..=80.0, "lock halves at (m/s)");
                slider(ui, &mut s.steer_min_deg, 1.0..=15.0, "min lock (°)");
                slider(ui, &mut s.countersteer, 0.0..=1.5, "countersteer assist");
                slider(ui, &mut s.yaw_stability, 0.0..=3.0, "yaw stability");
                slider(ui, &mut s.turn_in, 0.0..=3.0, "turn-in assist");
                slider(ui, &mut s.slip_stability, 0.0..=3.0, "slip stability");
                slider(ui, &mut s.steer_time, 0.0..=0.5, "steering time at 100 km/h (s)");
                slider(ui, &mut s.drift_assist, 0.0..=2.0, "drift assist");
                slider(ui, &mut s.drift_angle_deg, 10.0..=60.0, "drift angle (°)");
                slider(ui, &mut s.drift_entry_deg, 4.0..=30.0, "drift entry on power (°)");
                slider(ui, &mut s.drift_keep_speed, 0.0..=1.5, "drift keeps speed");
                slider(ui, &mut s.steer_to_grip, 0.0..=3.0, "front slip at full stick (× peak)");
                slider(ui, &mut s.handbrake_grip, 0.0..=1.0, "rear grip on handbrake");
                slider(ui, &mut s.handbrake_recovery, 0.05..=3.0, "handbrake recovery (s)");
                slider(ui, &mut s.gravity_scale, 1.0..=3.0, "gravity (g)");
                slider(ui, &mut s.air_control, 0.0..=3.0, "air control");
                slider(ui, &mut s.traction_limit, 0.3..=1.0, "traction limit");
                slider(ui, &mut s.roll_center, 0.0..=1.0, "roll centre");
            });
            egui::CollapsingHeader::new("Tyres").default_open(true).show(ui, |ui| {
                slider(ui, &mut s.grip, 0.5..=2.5, "grip (μ)");
                slider(ui, &mut s.grip_rear, 0.5..=1.5, "rear grip ×");
                slider(ui, &mut s.peak_slip_deg, 2.0..=20.0, "peak slip (°)");
                slider(ui, &mut s.slide_grip, 0.2..=1.0, "slide grip");
                slider(ui, &mut s.falloff_deg, 1.0..=40.0, "falloff (°)");
                slider(ui, &mut s.load_sensitivity, 0.0..=0.5, "load sensitivity");
                slider(ui, &mut s.combined_slip, 0.0..=1.0, "combined slip");
                slider(ui, &mut s.rolling_resistance, 0.0..=0.05, "rolling resistance");
                curve_preview(ui, &s);
            });
            egui::CollapsingHeader::new("Suspension").show(ui, |ui| {
                slider(ui, &mut s.spring_hz_front, 0.5..=5.0, "spring front (Hz)");
                slider(ui, &mut s.spring_hz_rear, 0.5..=5.0, "spring rear (Hz)");
                slider(ui, &mut s.damping, 0.05..=1.5, "damping bump");
                slider(ui, &mut s.rebound_damping, 0.05..=2.0, "damping rebound");
                slider(ui, &mut s.roll_bar_front, 0.0..=3.0, "roll bar front");
                slider(ui, &mut s.roll_bar_rear, 0.0..=3.0, "roll bar rear");
                slider(ui, &mut s.bump_travel, 0.02..=0.3, "bump travel (m)");
                slider(ui, &mut s.droop_travel, 0.02..=0.3, "droop travel (m)");
            });
            egui::CollapsingHeader::new("Body").show(ui, |ui| {
                slider(ui, &mut s.mass, 600.0..=3000.0, "mass (kg)");
                slider(ui, &mut s.weight_front, 0.3..=0.7, "weight on front");
                slider(ui, &mut s.com_height, -0.6..=0.4, "centre of mass height (m)");
                slider(ui, &mut s.inertia_scale, 0.3..=2.0, "inertia ×");
                slider(ui, &mut s.wheelbase, 2.0..=3.4, "wheelbase (m)");
                slider(ui, &mut s.track_width, 1.3..=2.0, "track width (m)");
            });
            egui::CollapsingHeader::new("Engine and gearbox").show(ui, |ui| {
                slider(ui, &mut s.peak_torque, 100.0..=1200.0, "peak torque (Nm)");
                slider(ui, &mut s.peak_rpm, 2000.0..=8000.0, "peak torque rpm");
                slider(ui, &mut s.redline_rpm, 4000.0..=10000.0, "redline");
                slider(ui, &mut s.final_drive, 2.0..=6.0, "final drive");
                slider(ui, &mut s.shift_up_rpm, 3000.0..=10000.0, "shift up rpm");
                slider(ui, &mut s.shift_down_rpm, 1500.0..=7000.0, "shift down rpm");
                slider(ui, &mut s.shift_time, 0.0..=0.6, "shift time (s)");
                slider(ui, &mut s.drive_front, 0.0..=1.0, "drive to front");
                slider(ui, &mut s.engine_brake, 0.0..=0.4, "engine braking (g)");
                for (i, gear) in s.gears.iter_mut().enumerate() {
                    slider(ui, gear, 0.5..=5.0, &format!("gear {}", i + 1));
                }
            });
            egui::CollapsingHeader::new("Brakes and aero").show(ui, |ui| {
                slider(ui, &mut s.brake_g, 0.3..=4.0, "brakes (g)");
                slider(ui, &mut s.brake_bias, 0.3..=0.9, "brake bias front");
                slider(ui, &mut s.brake_turn, 0.0..=1.0, "brakes tighten the turn");
                slider(ui, &mut s.drag, 0.0..=2.0, "drag");
                slider(ui, &mut s.downforce, 0.0..=4.0, "downforce");
                slider(ui, &mut s.downforce_front, 0.0..=1.0, "downforce front");
            });
            egui::CollapsingHeader::new("Input").show(ui, |ui| {
                slider(ui, &mut input.deadzone, 0.0..=0.3, "stick deadzone");
                slider(ui, &mut input.steer_exponent, 1.0..=3.0, "stick response");
                slider(ui, &mut input.key_steer_rise, 1.0..=20.0, "key steer in (1/s)");
                slider(ui, &mut input.key_steer_fall, 1.0..=30.0, "key steer out (1/s)");
                slider(ui, &mut input.key_pedal_rise, 1.0..=30.0, "key pedal in (1/s)");
            });
            egui::CollapsingHeader::new("Sound").default_open(true).show(ui, |ui| {
                slider(ui, &mut sound.pitch, 0.3..=2.0, "engine pitch");
                slider(ui, &mut sound.volume, 0.0..=1.5, "volume (M mutes)");
            });
            egui::CollapsingHeader::new("Camera").show(ui, |ui| {
                slider(ui, &mut view.fov_slow, 40.0..=90.0, "fov slow (°)");
                slider(ui, &mut view.fov_fast, 40.0..=110.0, "fov fast (°)");
                slider(ui, &mut view.distance, 3.0..=12.0, "distance (m)");
                slider(ui, &mut view.height, 0.5..=5.0, "height (m)");
                slider(ui, &mut view.swing, 0.5..=20.0, "swing (1/s)");
                slider(ui, &mut view.drift_look, 0.0..=1.0, "look along drift");
                slider(ui, &mut view.vertical_follow, 4.0..=40.0, "vertical follow (1/s)");
                slider(ui, &mut view.shake, 0.0..=2.0, "shake");
                slider(ui, &mut view.push, 0.0..=2.0, "moves with the g-forces");
                slider(ui, &mut view.motion_blur, 0.0..=1.5, "motion blur (shutter)");
            });
        });
    });
    if s != **spec {
        **spec = s;
    }
    Ok(())
}

fn curve_preview(ui: &mut egui::Ui, spec: &CarSpec) {
    let max = 40f32.to_radians();
    let values: Vec<f32> = (0..=80).map(|i| spec.lateral_curve(max * i as f32 / 80.0)).collect();
    plot(ui, "side force over slip angle 0…40°", 0.0..=1.05, &[("", egui::Color32::LIGHT_GREEN, values)]);
}

/// A minimal line plot: series share the vertical range.
fn plot(ui: &mut egui::Ui, title: &str, range: RangeInclusive<f32>, series: &[(&str, egui::Color32, Vec<f32>)]) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).small());
        for (name, color, values) in series {
            if !name.is_empty() {
                let last = values.last().copied().unwrap_or(0.0);
                ui.label(egui::RichText::new(format!("{name} {last:.1}")).small().color(*color));
            }
        }
    });
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().min(360.0), 64.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, egui::Color32::from_black_alpha(120));
    let (lo, hi) = (*range.start(), *range.end());
    let y = |v: f32| rect.bottom() - (v.clamp(lo, hi) - lo) / (hi - lo) * rect.height();
    if lo < 0.0 && hi > 0.0 {
        painter.hline(rect.x_range(), y(0.0), egui::Stroke::new(1.0, egui::Color32::from_gray(70)));
    }
    for (_, color, values) in series {
        if values.len() < 2 {
            continue;
        }
        let step = rect.width() / (values.len() - 1) as f32;
        let points: Vec<egui::Pos2> = values.iter().enumerate().map(|(i, v)| egui::pos2(rect.left() + i as f32 * step, y(*v))).collect();
        painter.add(egui::Shape::line(points, egui::Stroke::new(1.5, *color)));
    }
}

fn telemetry_panel(mut contexts: EguiContexts, panels: Res<Panels>, telemetry: Res<Telemetry>) -> Result {
    if !panels.telemetry {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let get = |f: fn(&Sample) -> f32| -> Vec<f32> { telemetry.samples.iter().map(f).collect() };
    use egui::Color32 as C;
    egui::Window::new("Telemetry (last 10 s)").default_pos([ctx.content_rect().right() - 400.0, 10.0]).show(ctx, |ui| {
        plot(ui, "speed km/h", 0.0..=300.0, &[("", C::WHITE, get(|s| s.speed))]);
        plot(ui, "rpm / gear", 0.0..=9000.0, &[("rpm", C::GOLD, get(|s| s.rpm)), ("gear×1000", C::LIGHT_BLUE, get(|s| s.gear * 1000.0))]);
        plot(ui, "pedals and wheel", -1.0..=1.0, &[
            ("throttle", C::GREEN, get(|s| s.throttle)),
            ("brake", C::RED, get(|s| s.brake)),
            ("steer", C::LIGHT_BLUE, get(|s| s.steer)),
        ]);
        plot(ui, "slip angle °", -30.0..=30.0, &[
            ("front", C::LIGHT_GREEN, get(|s| s.slip_front)),
            ("rear", C::from_rgb(255, 120, 60), get(|s| s.slip_rear)),
            ("body", C::WHITE, get(|s| s.body_slip)),
        ]);
        plot(ui, "yaw rate °/s", -120.0..=120.0, &[("actual", C::WHITE, get(|s| s.yaw)), ("asked", C::GOLD, get(|s| s.yaw_target))]);
        plot(ui, "acceleration g", -2.0..=2.0, &[("lat", C::LIGHT_BLUE, get(|s| s.lat_g)), ("long", C::GOLD, get(|s| s.long_g))]);
        plot(ui, "load kN", 0.0..=12.0, &[
            ("FL", C::LIGHT_GREEN, get(|s| s.loads[0] / 1000.0)),
            ("FR", C::GREEN, get(|s| s.loads[1] / 1000.0)),
            ("RL", C::from_rgb(255, 160, 80), get(|s| s.loads[2] / 1000.0)),
            ("RR", C::RED, get(|s| s.loads[3] / 1000.0)),
        ]);
        plot(ui, "grip used", 0.0..=2.0, &[
            ("FL", C::LIGHT_GREEN, get(|s| s.usage[0])),
            ("FR", C::GREEN, get(|s| s.usage[1])),
            ("RL", C::from_rgb(255, 160, 80), get(|s| s.usage[2])),
            ("RR", C::RED, get(|s| s.usage[3])),
        ]);
    });
    Ok(())
}
