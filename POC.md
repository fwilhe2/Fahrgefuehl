# Fahrgefühl: a PoC for a driving model that feels good

Goal of the PoC: **one car, one test ground, keyboard and gamepad, and a
driving model you can tune live** until it feels like an arcade-sim racer
(the Need for Speed / Burnout / Forza Horizon end of the scale): weight
transfer you can feel, controllable drifts, high speed that is stable and
exciting, and no fighting the car. No tracks, AI, menus or progression yet.

Everything below is free and open source (MIT, Apache-2.0 or similar).

---

## 1. Stack

| Need | Pick | License | Notes |
|---|---|---|---|
| Engine | **Bevy 0.20** | MIT / Apache-2.0 | Same version as `myengine`, so the knowledge and some code carry over. |
| Rigid body, collisions, ray/shape casts | **avian3d 0.8** | MIT / Apache-2.0 | ECS-native, made for Bevy. Supports Bevy 0.20. |
| Gamepad | Bevy's `gamepad` feature (gilrs) | MIT / Apache-2.0 | On Linux it links **libudev** (LGPL, systemd), so `systemd-devel` is needed to build. `myengine` leaves it out on purpose; here we need it. Includes rumble. |
| Input mapping | own small `Controls` resource (or `leafwing-input-manager 0.22`) | MIT / Apache-2.0 | A racing game has four axes (throttle, brake, steer, handbrake), so I'd write it ourselves and skip the dependency. |
| Live tuning UI | **bevy_egui 0.43** + **bevy-inspector-egui 0.38** (+ `egui_plot`) | MIT / Apache-2.0 | Sliders for every parameter and live telemetry plots. This matters more than anything else on the list. |
| Particles (smoke, sparks) | bevy_hanabi 0.20 (later) | MIT / Apache-2.0 | GPU particles. Leave it out of the PoC if it causes trouble on WebGPU/Polaris. |
| Sound | synthesised, as in `tranquility::sound` | ours | An engine note driven by RPM and load, plus tyre squeal driven by slip. Synthesis fits this well. |
| Config | RON or TOML file for car presets, hot reloaded | MIT / Apache-2.0 | Save good tunings and compare them. |

I checked crates.io on 2026-12-21: each of the crates above has a release
that depends on `bevy ^0.20`.

**Alternatives I considered:**
- **bevy_rapier3d 0.37** (Apache-2.0) is more mature than avian but less
  Bevy-native. Either works, because the car model does not depend on the
  physics engine. It only needs "apply force at point" and "ray/shape cast".
- **Godot 4** (MIT) is fully open source and has a `VehicleBody3D` and an
  editor, so iteration would be faster. Its built-in vehicle is known to feel
  floaty, though, so we'd write our own model anyway. Going with Godot would
  also throw away the Bevy experience and the `myengine` code.
- **No physics crate at all**, as `tranquility::vehicle` does: this gives
  full control, but then we'd have to write car-vs-wall and car-vs-car
  collision ourselves. Avian is worth having for that.

---

## 2. The driving model: an arcade raycast car

This is the standard approach used by most arcade-sim racers. The car is
**one rigid body**, and the "wheels" are only casts down from the chassis.
Wheels have no colliders of their own.
Every physics substep, for each wheel:

1. **Suspension**: shape-cast (a sphere or a short cylinder is smoother than
   a ray over kerbs) down along the car's −Y axis. From the compression,
   spring force = `k·x + c·ẋ`, applied at the mount point. Also add an
   anti-roll bar per axle. Weight transfer then comes out of the
   simulation instead of being faked.
2. **Load**: `Fz` = suspension force. Every tyre force below scales with it,
   so braking pushes the nose down and gives the front axle more grip. That
   is the core of feeling the weight.
3. **Tyre forces** in the wheel's contact frame, from its velocity
   `(v_long, v_lat)`:
   - **Lateral**: slip angle `α = atan2(v_lat, |v_long|)`, then
     `Fy = −μ·Fz·curve(α)`. The `curve` is a simplified Pacejka (or
     piecewise linear): it rises steeply, peaks around 6–10°, then **falls
     off gently** to about 70–80 % of the peak. A gentle fall-off makes
     drifts controllable. A sharp cliff makes the car snap.
   - **Longitudinal**: engine and brake torque become a force directly,
     limited by `μ·Fz`. **Don't integrate wheel spin** in the PoC. Wheel
     angular velocity is stiff and finicky, and arcade games mostly skip it.
     We can fake wheelspin as "throttle force exceeds grip, so rear lateral
     grip drops".
   - **Friction circle**: scale `(Fx, Fy)` down so that its length stays at
     or below `μ·Fz`. Hard braking then really does cost cornering grip.
4. **Drivetrain**: a torque curve over RPM, 5–6 gears, and an automatic
   gearbox with a short torque cut on each shift (very important for feel
   and sound). Then a rev limiter and a final drive. RWD first; AWD/FWD
   become a split ratio later.
5. **Aero**: drag `∝ v²` (this sets the top speed) and downforce `∝ v²`
   (makes high-speed corners stable).

Integrate at a **fixed 120–240 Hz** (avian substeps, or `FixedUpdate` at
that rate) and interpolate the visuals. Otherwise the springs jitter and
the car feels different at different frame rates.

### The arcade layer: "cheats" that make it feel good

These are what separate NFS from a sim. Each one gets a toggle and a
strength slider:

- **Speed-sensitive steering**: full lock at parking speed, a few degrees at
  250 km/h. This is the single most important assist for keyboard players.
- **Steering ramp for digital input**: keys don't snap to full lock. Steering
  ramps in over about 0.15 s and returns faster. Throttle ramps too.
- **Countersteer assist**: during a slide, the front wheels drift toward the
  direction of travel on their own. Drifting then needs only a nudge.
- **Yaw stabilisation**: a torque that damps yaw rate beyond what steering
  asks for. It catches spins without killing drifts. Weaken it while the
  handbrake is held.
- **Handbrake / drift initiation**: cuts rear lateral grip for as long as it
  is held, then lets the grip recover over about 0.5 s instead of snapping.
- **Drift grip floor**: past the peak slip angle, rear grip doesn't fall
  below a tunable floor. This holds long, steady drifts.
- **Low COM, extra gravity**: the centre of mass sits lower than the visual
  model suggests, and gravity is 1.5–2 g on the body only. This stops the
  car feeling floaty, keeps it planted and makes flipping hard.
- **Air control and auto-level**: in the air, a small torque turns the car
  toward a level landing and lets the stick add some pitch and roll.
- **Anti-flip / reset**: one button to reset onto the wheels.
- **Wall glance**: low friction and restitution on chassis-vs-wall
  contacts, plus removing part of the velocity component into the wall.
  Then a wall scrape costs speed but doesn't stop the car or spin it.

---

## 3. Input

- A `Controls { throttle, brake, steer, handbrake, reset }` resource,
  written by one system and read by the car. The car never sees a key or a
  button, which means a replay or a bot can drive it in the same way.
- **Keyboard**: WASD and arrows, Space = handbrake, R = reset. The digital
  input goes through the ramps above.
- **Gamepad**: triggers for throttle/brake, left stick X for steering, A or
  RB for handbrake. Needs a **deadzone** (about 0.08) and a **response
  curve** on steering (exponent 1.5–2: precise near the centre, full lock at
  the edge). Both get sliders.
- **Rumble** grows with tyre slip, kerbs and landings. It's cheap and adds a
  lot.
- Hot-plugging and several pads: Bevy's `Gamepad` entities handle this. Use
  the first one connected.

---

## 4. Feel beyond physics ("juice")

How a car feels is half physics and half presentation. Add these in this
order:

1. **Chase camera**: a spring-damper follows a point behind the car. It
   lags on acceleration, lets the car rotate a little in the frame during a
   drift (it looks along the velocity, not the heading), and comes back
   smoothly. **FOV widens** with speed (for example 65° → 80°). This is the
   biggest single contribution to the sense of speed.
2. **Engine and tyre sound**: synthesised (see `tranquility::sound`). Pitch
   follows RPM, timbre follows load, and a squeal follows slip energy.
3. **Small camera shake** at high speed and on landings, plus Bevy's built-in
   `MotionBlur` on the camera.
4. **Skid marks** (a decal ribbon per rear wheel, fed by slip) and **tyre
   smoke**.
5. A visible **body roll/pitch** exaggeration on the mesh only. The physics
   stays as it is, but the visual body leans a bit more than the simulated
   one.

Show a speedometer, RPM, gear and slip gauges in a simple HUD.

---

## 5. Test ground

The track's geometry needs to be quick to generate, not pretty:

- A large flat **skidpad** with a grid texture (speed is readable against
  it) and cones: a circle, a slalom, a braking zone with distance markers.
- A **closed loop of road** extruded from a spline centreline: straights, a
  hairpin, a fast sweeper, a **banked** corner, a chicane. Low walls along
  the edges. Mesh and collider come from the same data.
- **Bumps, a crest and a jump**: to test the suspension and air control.
- A **lap/sector timer**: it gives a number to compare tunings by, besides
  gut feeling.

Lighting: a sun, shadows and a sky. That's all.

---

## 6. Tuning tools (the real point of the PoC)

- **An egui panel** with every parameter in section 2 grouped (suspension,
  tyres, drivetrain, aero, assists), each assist with on/off. **Save/load
  presets** to RON files, for example `grippy.ron`, `drifty.ron`,
  `muscle.ron`.
- **Telemetry plots** over the last 10 s: speed, RPM/gear, slip angle per
  axle, load per wheel, yaw rate vs. steering-requested yaw rate.
- **Gizmos** in the world: suspension rays, force vectors per wheel (coloured
  by how close to the grip limit), velocity vector, COM.
- **Input recording and replay**: record a lap's `Controls`, change a
  parameter, replay the same inputs and compare telemetry. This is cheap,
  because `Controls` is the only way in.
- `myengine`'s screenshot and video recording (`TRANQUILITY_RECORD`) is
  worth copying so we can share clips of a tuning.

---

## 7. Milestones

| # | What | Done when |
|---|---|---|
| M0 | Project skeleton: Bevy + avian + gamepad feature, flat plane, a box car, chase camera, `Controls` from keyboard and pad | A box drives around (forces at the COM only), and both input devices work |
| M1 | Raycast suspension and tyre model on flat ground, gizmos | The car squats, dives and rolls visibly; corners; understeers when pushed; brakes in a straight line |
| M2 | egui tuning panel, presets, telemetry | Every number from section 2 can be changed live, and presets save and load |
| M3 | Drivetrain (gears, torque curve) and arcade layer (section 2) | A keyboard player can hold a drift around the skidpad circle; a pad player can do it smoothly; 250 km/h on the straight feels stable |
| M4 | Test track with walls, bumps, jump; lap timer; reset | A clean lap without spinning on a wall touch; landings don't bounce or flip |
| M5 | Juice: camera springs + FOV, engine/tyre sound, rumble, skid marks, motion blur | Subjective: it is fun to do laps for 10 minutes |

M0–M3 are the actual experiment. M4–M5 tell us whether it's fun.

All six are built. Beyond the plan, there is now a game around it: races
against five rivals, time trials with a ghost, boost and drift points, a
menu, and a world to drive in (see `README.md`).

**Concrete feel targets** to check against (adjust once we've driven it):
0–100 km/h in about 4–5 s; top speed about 260 km/h; a 90° corner at
100 km/h takes no braking with grip tyres; letting go of the stick in a
drift recovers to straight within about 1 s; the car never needs more than
one reset per lap.

---

## 8. Reuse from `myengine`

- `crates/tranquility/src/vehicle.rs` already has a sprung-wheel rigid-body
  car with load-dependent friction, anti-roll bars and a fixed 240 Hz step.
  It's tuned for realism and soil (the rover), and has no aero, gearbox or
  drift assists. Still, it's a good reference for the suspension and
  integration, and it shows the conventions (x right, y up, −z forward).
- `tranquility::sound` for synthesised engine sound.
- The screenshot/bench/record env vars as a pattern for automated checks.

I would **not** build this as an app inside `myengine`. That engine is
about streamed worlds, floating origins and walking; a racing PoC needs
none of it, and it would pull in a heavy, quite specialised dependency. A
new small cargo project is better: copy the few modules needed (sound,
maybe record), and use the same `profile.dev` settings (dependencies at
opt-level 3) so physics runs fast in debug builds.

---

## 9. Risks

- **Bevy breaks its API every release** (roughly every 3–4 months), and
  crates like avian and egui follow with a delay. Pin to 0.20 and upgrade
  only on purpose.
- **Build times**: a cold Bevy build takes about 25 min on the laptop.
  Share a `CARGO_TARGET_DIR` with `myengine` where possible, and keep the
  feature set small.
- **Feel is subjective and tuning eats time.** The tuning UI, telemetry and
  replay (section 6) exist so that time goes into decisions, not
  guesswork. Build them early (M2), not last.
- **libudev** for gamepads on Linux: needs `systemd-devel` at build time
  and doesn't apply to the wasm build (in the browser, gilrs uses the
  Gamepad API).

---

## 10. Decisions

1. **Native only.** No wasm build; bevy_hanabi and egui plugins are fine.
2. **This directory**, its own cargo project, not part of `myengine`.
3. **A sports car first**: front-engined, rear-driven, grippy but able to
   drift (`presets/sports.ron`).
4. **Several cars eventually.** So the tuning (`CarSpec`) and input
   (`CarInput`) are components on each car, not global resources, and
   chassis-vs-chassis collision comes from avian.
