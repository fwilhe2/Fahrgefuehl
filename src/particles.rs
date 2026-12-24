//! Smoke, dust, sparks and exhaust flames: flat soft discs turned to the
//! camera, all in two meshes rebuilt each frame, one mixed over the
//! picture and one added to it.

use bevy::{
    camera::visibility::NoFrustumCulling,
    light::NotShadowCaster,
    mesh::MeshVertexBufferLayoutRef,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline, MeshPipelineKey},
    prelude::*,
    render::render_resource::{AsBindGroup, BlendComponent, BlendFactor, BlendOperation, RenderPipelineDescriptor, SpecializedMeshPipelineError},
};

use crate::{
    autobahn::Road,
    car::{CarSpec, CarState},
    shapes::Shape,
    textures,
    weather::Weather,
};
use avian3d::prelude::LinearVelocity;

#[derive(Clone, Copy)]
struct Particle {
    at: Vec3,
    velocity: Vec3,
    age: f32,
    life: f32,
    /// Size at birth and at the end, m.
    size: (f32, f32),
    color: Vec3,
    alpha: f32,
    /// Slowed by the air, 1/s, and pulled down, m/s².
    drag: f32,
    fall: f32,
    /// Added light, not mixed over.
    glows: bool,
    /// Drawn out along its way, s.
    streak: f32,
    turn: f32,
}

const MOST: usize = 900;

#[derive(Resource, Default)]
pub struct Particles {
    all: Vec<Particle>,
    seed: u32,
    smoke: Handle<Mesh>,
    glow: Handle<Mesh>,
}

/// What each car still owes and did last, for particles.
#[derive(Component, Default)]
struct Emits {
    owed: [f32; 4],
    sparks: f32,
    flame: f32,
    gear: i32,
    pop: f32,
}

/// Drawn where its mesh says, wherever the world's origin is.
#[derive(Component)]
pub struct Stays;

/// The world has moved by −`delta` (see `autobahn`).
pub fn shift(world: &mut World, delta: Vec3) {
    if let Some(mut particles) = world.get_resource_mut::<Particles>() {
        for p in &mut particles.all {
            p.at -= delta;
        }
    }
}

/// The world has moved and turned.
pub fn turn(world: &mut World, place: impl Fn(Vec3) -> Vec3, by: Quat) {
    if let Some(mut particles) = world.get_resource_mut::<Particles>() {
        for p in &mut particles.all {
            (p.at, p.velocity) = (place(p.at), by * p.velocity);
        }
    }
}

/// Where pictures are smoothed by the ones before (at low quality), what flies
/// about is hardly seen: it is somewhere else each time, and doesn't say so. It
/// leaves a mark where it is, in the picture's alpha, which nothing else needs:
/// there the new picture counts (see `changes.wesl`). And it ends softly where
/// something solid is.
#[derive(Asset, TypePath, AsBindGroup, Clone, Default)]
struct Fresh {}

type Flying = ExtendedMaterial<StandardMaterial, Fresh>;

impl MaterialExtension for Fresh {
    fn specialize(_: &MaterialExtensionPipeline, descriptor: &mut RenderPipelineDescriptor, _: &MeshVertexBufferLayoutRef, key: MaterialExtensionKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        let Some(fragment) = descriptor.fragment.as_mut() else { return Ok(()) };
        if key.mesh_key.contains(MeshPipelineKey::DEPTH_PREPASS) {
            fragment.shader_defs.push("THINS_OUT".into());
        }
        if !key.mesh_key.contains(MeshPipelineKey::TEMPORAL_JITTER) {
            return Ok(());
        }
        fragment.shader_defs.push("LEAVES_A_MARK".into());
        let added = key.mesh_key.intersection(MeshPipelineKey::BLEND_RESERVED_BITS) == MeshPipelineKey::BLEND_PREMULTIPLIED_ALPHA;
        for blend in fragment.targets.iter_mut().flatten().filter_map(|t| t.blend.as_mut()) {
            blend.alpha = BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::OneMinusSrcAlpha, operation: BlendOperation::Add };
            if added {
                blend.color = BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation: BlendOperation::Add };
            }
        }
        Ok(())
    }
}

pub struct ParticlePlugin;

impl Plugin for ParticlePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Flying>::default());
        app.add_systems(Startup, setup).add_systems(Update, equip).add_systems(PostUpdate, (emit, fly).chain().after(TransformSystems::Propagate));
    }
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<Flying>>, mut images: ResMut<Assets<Image>>) {
    let puff = images.add(puff_texture());
    let spot = images.add(spot_texture());
    let material = |texture: Handle<Image>, mode: AlphaMode| Flying {
        base: StandardMaterial { base_color_texture: Some(texture), alpha_mode: mode, unlit: true, double_sided: true, cull_mode: None, ..default() },
        extension: Fresh {},
    };
    let (smoke, glow) = (meshes.add(empty()), meshes.add(empty()));
    for (mesh, material) in [(smoke.clone(), material(puff, AlphaMode::Blend)), (glow.clone(), material(spot, AlphaMode::Add))] {
        commands.spawn((Stays, Name::new("Particles"), Mesh3d(mesh), MeshMaterial3d(materials.add(material)), Transform::default(), NoFrustumCulling, NotShadowCaster));
    }
    commands.insert_resource(Particles { all: Vec::new(), seed: 1, smoke, glow });
}

/// A mesh needs something in it: one triangle of no size.
fn empty() -> Mesh {
    let mut shape = Shape::default();
    shape.quad([Vec3::ZERO; 4], Vec3::ZERO);
    shape.mesh()
}

/// A ragged soft puff.
fn puff_texture() -> Image {
    textures::tiling(128, true, |x, y| {
        let p = Vec2::new(x as f32, y as f32) / 64.0 - 1.0 + 1.0 / 128.0;
        let ragged = 0.62 + 0.75 * (textures::fbm(p.x * 2.6 + 9.0, p.y * 2.6 + 9.0, 0, 4, 201) - 0.25);
        let d = (1.0 - p.length()).clamp(0.0, 1.0);
        let soft = d * d * (3.0 - 2.0 * d);
        let light = 0.86 + 0.24 * (textures::fbm(p.x * 2.0 + 3.0, p.y * 2.0, 0, 3, 202) - 0.2 * p.y - 0.3);
        [light, light, light, (soft * ragged * 1.5).min(1.0)]
    })
}

pub fn spot_texture() -> Image {
    textures::tiling(64, true, |x, y| {
        let p = Vec2::new(x as f32, y as f32) / 32.0 - 1.0 + 1.0 / 64.0;
        let d = (1.0 - p.length()).clamp(0.0, 1.0);
        [1.0, 1.0, 1.0, d * d]
    })
}

fn equip(mut commands: Commands, cars: Query<Entity, (With<LinearVelocity>, With<CarState>, Without<Emits>)>) {
    for car in &cars {
        commands.entity(car).insert(Emits::default());
    }
}

impl Particles {
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 8) as f32 / 16_777_216.0
    }

    /// Anywhere within a unit cube around nothing.
    fn jitter(&mut self) -> Vec3 {
        Vec3::new(self.random(), self.random(), self.random()) * 2.0 - 1.0
    }

    /// A burst of coloured sparks: a goal.
    pub fn burst(&mut self, at: Vec3, color: Vec3) {
        for _ in 0..260 {
            let (j, r) = (self.jitter(), self.random());
            self.add(Particle {
                at,
                velocity: j.normalize_or(Vec3::Y) * (8.0 + 34.0 * r) + Vec3::Y * 8.0,
                age: 0.0,
                life: 0.7 + 1.3 * r,
                size: (0.34, 0.06),
                color: color * 6.0,
                alpha: 1.0,
                drag: 1.1,
                fall: 9.8,
                glows: true,
                streak: 0.03,
                turn: 0.0,
            });
        }
    }

    /// Steam, or smoke: 0 white, 1 black.
    pub fn smoke(&mut self, at: Vec3, v: Vec3, dark: f32) {
        let (j, r) = (self.jitter(), self.random());
        self.add(Particle {
            at: at + j * 0.2,
            velocity: v * 0.5 + j * 0.5 + Vec3::Y * (1.3 + r),
            age: 0.0,
            life: 1.1 + 1.0 * r + 0.8 * dark,
            size: (0.35, 2.0 + 1.4 * r + dark),
            color: Vec3::splat(0.86 * (1.0 - dark) + 0.015),
            alpha: 0.18 + 0.38 * dark,
            drag: 1.5,
            fall: -1.0,
            glows: false,
            streak: 0.0,
            turn: r * std::f32::consts::TAU,
        });
    }

    pub fn flame(&mut self, at: Vec3, v: Vec3) {
        let (j, r) = (self.jitter(), self.random());
        self.add(Particle {
            at: at + j * Vec3::new(0.45, 0.1, 0.45),
            velocity: v * 0.9 + j * 0.5 + Vec3::Y * (1.5 + 1.8 * r),
            age: 0.0,
            life: 0.22 + 0.35 * r,
            size: (0.75, 0.16),
            color: Vec3::new(5.0, 1.5 + 1.2 * r, 0.22),
            alpha: 0.9,
            drag: 1.0,
            fall: -2.0,
            glows: true,
            streak: 0.0,
            turn: r * std::f32::consts::TAU,
        });
    }

    /// What a firework leaves on its way up.
    pub fn trail(&mut self, at: Vec3) {
        let (j, r) = (self.jitter(), self.random());
        self.add(Particle { at, velocity: j * 1.5, age: 0.0, life: 0.25 + 0.35 * r, size: (0.45, 0.15), color: Vec3::new(5.0, 3.2, 1.4), alpha: 0.8, drag: 1.0, fall: 4.0, glows: true, streak: 0.0, turn: 0.0 });
    }

    /// A ball of stars, high up.
    pub fn firework(&mut self, at: Vec3, color: Vec3) {
        let fast = 30.0 + 18.0 * self.random();
        for n in 0..130 {
            let (j, r) = (self.jitter().normalize_or(Vec3::Y), self.random());
            // A few white ones in the middle.
            let (speed, color) = if n % 6 == 0 { (0.45 * fast, Vec3::splat(6.0)) } else { (fast * (0.92 + 0.12 * r), color) };
            self.add(Particle { at, velocity: j * speed, age: 0.0, life: 1.2 + 0.9 * r, size: (0.40, 0.18), color, alpha: 1.0, drag: 1.2, fall: 4.0, glows: true, streak: 0.04, turn: 0.0 });
        }
    }

    /// Something blows up.
    pub fn bang(&mut self, at: Vec3) {
        // There must be room for it.
        let much = self.all.len().min(260);
        self.all.drain(..much);
        for n in 0..210 {
            let (j, r) = (self.jitter().normalize_or(Vec3::Y), self.random());
            let up = Vec3::new(j.x, j.y.abs(), j.z);
            let (velocity, life, size, color, glows, fall, streak) = match n {
                0..90 => (up * (2.0 + 9.0 * r), 0.35 + 0.6 * r, (2.6, 0.8), Vec3::new(8.0, 2.6 + r, 0.4), true, -1.5, 0.0),
                90..140 => (up * (2.0 + 5.0 * r) + Vec3::Y * 2.0, 2.2 + 2.0 * r, (1.4, 5.5), Vec3::splat(0.03), false, -0.8, 0.0),
                _ => (up * (8.0 + 18.0 * r), 0.8 + 1.0 * r, (0.07, 0.03), Vec3::new(14.0, 6.0, 1.5), true, 9.8, 0.02),
            };
            self.add(Particle { at: at + j * 0.6, velocity, age: 0.0, life, size, color, alpha: if glows { 1.0 } else { 0.7 }, drag: 1.4, fall, glows, streak, turn: r * std::f32::consts::TAU });
        }
    }

    /// Glass and paint, off a dent.
    pub fn splinters(&mut self, at: Vec3, v: Vec3, count: usize) {
        for _ in 0..count.min(40) {
            let (j, r) = (self.jitter(), self.random());
            self.add(Particle {
                at: at + j * 0.2,
                velocity: v * (0.4 + 0.5 * r) + j * 3.0 + Vec3::Y * (1.0 + 2.5 * r),
                age: 0.0,
                life: 0.5 + 0.7 * r,
                size: (0.05, 0.04),
                color: Vec3::splat(0.35 + 0.5 * r),
                alpha: 0.95,
                drag: 0.5,
                fall: 9.8,
                glows: false,
                streak: 0.0,
                turn: r * std::f32::consts::TAU,
            });
        }
    }

    fn add(&mut self, p: Particle) {
        if self.all.len() < MOST {
            self.all.push(p);
        }
    }
}

fn emit(
    time: Res<Time>,
    mut particles: ResMut<Particles>,
    camera: Single<&GlobalTransform, With<Camera3d>>,
    mut cars: Query<(&CarSpec, &CarState, &GlobalTransform, &LinearVelocity, &mut Emits)>,
    weather: Res<Weather>,
    road: Option<Res<Road>>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let eye = camera.translation();
    for (spec, state, transform, velocity, mut emits) in &mut cars {
        let at = transform.translation();
        if at.distance_squared(eye) > 220.0 * 220.0 {
            continue;
        }
        let v = velocity.0;
        // No spray where the rain doesn't get.
        let wet = weather.wet > 0.25 && !road.as_ref().and_then(|r| r.roof(at)).is_some_and(|r| r.covers(at));
        for i in 0..4 {
            let wheel = &state.wheels[i];
            let slide = wheel.sliding(spec);
            // Tyre smoke on the road, dust and dirt off it.
            let strength = if !wheel.grounded {
                0.0
            } else if wheel.soft {
                ((state.speed.abs() - 4.0) / 20.0).clamp(0.0, 0.7) + 0.6 * slide
            } else if wet {
                // Spray, from the rear wheels most.
                ((state.speed.abs() - 9.0) / 40.0).clamp(0.0, 1.0) * weather.wet * if i < 2 { 0.5 } else { 1.1 }
            } else if slide > 0.25 && state.speed.abs() > 3.0 {
                slide
            } else {
                0.0
            };
            if strength <= 0.0 {
                emits.owed[i] = 0.0;
                continue;
            }
            emits.owed[i] += dt * 34.0 * strength;
            while emits.owed[i] >= 1.0 {
                emits.owed[i] -= 1.0;
                let (j, r, s) = (particles.jitter(), particles.random(), particles.random());
                let from = transform.transform_point(wheel.contact) + Vec3::Y * 0.16 + j * 0.1;
                let soft = wheel.soft;
                particles.add(Particle {
                    at: from,
                    velocity: v * 0.32 + j * 1.3 + Vec3::Y * 0.7,
                    age: 0.0,
                    life: if soft { 0.9 + 0.8 * r } else { 1.1 + 1.2 * r },
                    size: (0.45, if soft || wet { 2.4 } else { 3.4 } + s),
                    color: if soft { Vec3::new(0.42, 0.33, 0.20) } else { Vec3::new(0.80, 0.80, 0.82) },
                    alpha: if soft { 0.42 } else if wet { 0.17 } else { 0.18 + 0.24 * slide },
                    drag: 2.2,
                    fall: if soft { 0.6 } else { -0.5 },
                    glows: false,
                    streak: 0.0,
                    turn: r * std::f32::consts::TAU,
                });
            }
        }
        // Sparks where steel meets concrete.
        if state.on_wall && state.speed.abs() > 8.0 {
            emits.sparks += dt * (state.speed.abs() * 3.5).min(160.0);
            let right = transform.right().as_vec3();
            while emits.sparks >= 1.0 {
                emits.sparks -= 1.0;
                let (j, r) = (particles.jitter(), particles.random());
                let side = state.wall_side;
                let from = transform.transform_point(Vec3::new(side * 0.95, -0.25 + 0.2 * j.y, j.z * 1.9));
                particles.add(Particle {
                    at: from,
                    velocity: v * (0.55 + 0.4 * r) - right * side * (1.0 + 3.0 * r) + j * 1.6 + Vec3::Y * (1.0 + 2.4 * r),
                    age: 0.0,
                    life: 0.25 + 0.5 * r,
                    size: (0.030, 0.012),
                    color: Vec3::new(14.0, 7.0, 2.0),
                    alpha: 1.0,
                    drag: 0.8,
                    fall: 9.8,
                    glows: true,
                    streak: 0.022,
                    turn: 0.0,
                });
            }
        }
        // Flames from the pipes: blue with boost, a pop with an upshift.
        if state.gear > emits.gear && emits.gear > 0 && state.throttle > 0.7 {
            emits.pop = 0.07;
        }
        emits.gear = state.gear;
        emits.pop = (emits.pop - dt).max(0.0);
        if state.boosting || emits.pop > 0.0 {
            emits.flame += dt * if state.boosting { 110.0 } else { 160.0 };
            while emits.flame >= 1.0 {
                emits.flame -= 1.0;
                for side in [-1.0f32, 1.0] {
                    let (j, r) = (particles.jitter(), particles.random());
                    let road = spec.mount(0).y - spec.wheel_radius;
                    let from = transform.transform_point(Vec3::new(side * 0.57, road + 0.455, 2.24)) + j * 0.015;
                    let back = transform.back().as_vec3();
                    let color = if state.boosting { Vec3::new(1.2, 3.2, 9.0).lerp(Vec3::new(5.0, 4.0, 6.0), r * r) } else { Vec3::new(8.0, 3.6, 0.9) };
                    particles.add(Particle {
                        at: from,
                        velocity: v + back * (6.0 + 5.0 * r) + j * 0.35,
                        age: 0.0,
                        life: 0.05 + 0.07 * r,
                        size: (0.17, 0.05),
                        color,
                        alpha: 0.75,
                        drag: 0.0,
                        fall: -1.0,
                        glows: true,
                        streak: 0.0,
                        turn: 0.0,
                    });
                }
            }
        } else {
            emits.flame = 0.0;
        }
    }
}

/// Moves them on and draws them.
fn fly(
    time: Res<Time>,
    weather: Res<Weather>,
    mut particles: ResMut<Particles>,
    camera: Single<&GlobalTransform, With<Camera3d>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut blank: Local<bool>,
    mut eye_before: Local<Vec3>,
    road: Option<Res<Road>>,
) {
    let dt = time.delta_secs();
    let particles = &mut *particles;
    particles.all.retain_mut(|p| {
        p.age += dt;
        p.velocity *= (-p.drag * dt).exp();
        p.velocity.y -= p.fall * dt;
        p.at += p.velocity * dt;
        if p.glows && p.at.y < 0.05 && p.velocity.y < 0.0 {
            p.velocity.y *= -0.4;
        }
        p.age < p.life
    });
    let rain = weather.rain > 0.02;
    // They are drawn as they are, whatever the light: it has to be said.
    let light = weather.glare();
    if particles.all.is_empty() && *blank && !rain {
        return;
    }
    *blank = particles.all.is_empty() && !rain;
    let eye = camera.translation();
    // Far ones first, so near ones mix over them.
    particles.all.sort_by(|a, b| b.at.distance_squared(eye).total_cmp(&a.at.distance_squared(eye)));
    let (right, up) = (camera.right().as_vec3(), camera.up().as_vec3());
    let (mut smoke, mut glow) = (Shape::default(), Shape::default());
    for p in &particles.all {
        let t = p.age / p.life;
        let size = p.size.0 + (p.size.1 - p.size.0) * t.sqrt();
        let (x, y) = if p.streak > 0.0 {
            let toward = (p.at - eye).normalize_or(Vec3::Z);
            let along = p.velocity * p.streak;
            (along.cross(toward).normalize_or(right) * size, along + along.normalize_or(up) * size)
        } else {
            let (sin, cos) = (p.turn + t * 0.7).sin_cos();
            ((right * cos + up * sin) * size * 0.5, (up * cos - right * sin) * size * 0.5)
        };
        // Quickly in, slowly out; and thin close to the camera.
        let near = ((p.at.distance(eye) - 0.8) / 2.0).clamp(0.0, 1.0);
        let alpha = p.alpha * (t * 12.0).min(1.0) * (1.0 - t) * near;
        let shape = if p.glows { &mut glow } else { &mut smoke };
        let from = shape.positions.len();
        shape.quad([p.at - x - y, p.at + x - y, p.at + x + y, p.at - x + y], if p.glows { p.color } else { p.color * light });
        for c in &mut shape.colors[from..] {
            c[3] = alpha;
        }
    }
    if rain {
        // Drops in a box that goes with the camera, each falling through
        // it over and over; drawn as long as they move past the eye.
        let moved = if dt > 0.0 { (eye - *eye_before) / dt } else { Vec3::ZERO };
        let moved = if moved.length() > 120.0 { Vec3::ZERO } else { moved };
        let fall = Vec3::new(1.2, -11.0, 0.6);
        const BOX: Vec3 = Vec3::new(26.0, 12.0, 26.0);
        let t = time.elapsed_secs();
        // In a tunnel one sees it only outside, before the mouth.
        let roof = road.and_then(|r| r.roof(eye));
        for k in 0..(420.0 * weather.rain) as i32 {
            let r = |n: u32| textures::hash(k, n as i32, 911);
            let home = Vec3::new(r(0), r(1), r(2)) * BOX + fall * t;
            let at = eye + (home - eye).rem_euclid(BOX) - BOX / 2.0;
            let away = at - eye;
            if away.dot(camera.forward().as_vec3()) < 0.8 || roof.as_ref().is_some_and(|r| r.covers(at)) {
                continue;
            }
            let along = (fall - moved) * 0.016;
            let across = along.cross(away.normalize_or(Vec3::Z)).normalize_or(right) * 0.008;
            let from = smoke.positions.len();
            smoke.quad([at - across - along, at + across - along, at + across + along, at - across + along], Vec3::new(0.78, 0.82, 0.88) * light);
            for c in &mut smoke.colors[from..] {
                c[3] = 0.55 * ((away.length() - 2.0) / 3.0).clamp(0.0, 1.0);
            }
        }
    }
    *eye_before = eye;
    for (shape, handle) in [(smoke, &particles.smoke), (glow, &particles.glow)] {
        let mesh = if shape.is_empty() { empty() } else { shape.mesh() };
        let _ = meshes.insert(handle.id(), mesh);
    }
}
