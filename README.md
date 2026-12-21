# Fahrgefühl

A proof of concept for arcade-sim driving that feels good (see `POC.md`):
Bevy 0.20, avian3d for rigid bodies and collisions, our own ray-cast car
model on top. Keyboard and gamepad.

```sh
cargo run                         # drive; loads presets/sports.ron
cargo run -- presets/other.ron    # drive another preset
cargo run -- bench                # scripted manoeuvres, no window: the numbers to tune against
RACING_TRACE=drift cargo run -- bench   # …and print one manoeuvre (drift, flick, liftoff) every 0.1 s
cargo run -- bench-jump           # only the landings: drops, the ramp, the humps
RACING_TRACE=jump cargo run -- bench-jump   # …every step of each landing (or humps: the run at 50 km/h)
cargo run -- bench-wall           # only the wall glances
cargo run -- bench-steer          # steering steps at speed: response, overshoot, letting go
cargo run -- bench-lap            # the bot drives three laps of the circuit: lap times to compare tunings
cargo run -- bench-replay replays/drift-demo.ron [preset.ron]   # a recorded drive, headless
```

The car starts on the grid of the circuit: 2.6 km with a fast sweeper, a
chicane, a hairpin, a crest and a banked 180°, walls on both sides, a lap
timer with three sectors. `T` switches to the proving ground (runway,
wall, slalom, skidpad, humps, jump) and back.

### Build dependencies on Linux

Besides Rust, the build needs a C toolchain, pkg-config and the headers of
ALSA (sound), libudev (gamepads), X11 and Wayland with xkbcommon (windows).

Debian and Ubuntu:

```sh
sudo apt install build-essential pkg-config libasound2-dev libudev-dev \
    libx11-dev libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev
```

Fedora:

```sh
sudo dnf install gcc gcc-c++ pkgconf-pkg-config alsa-lib-devel systemd-devel \
    libX11-devel libxkbcommon-devel libxkbcommon-x11 wayland-devel
```

A missing package shows up as a build script failing with "Package alsa
was not found" (or libudev, wayland-client): install the package above
and run `cargo run` again.

## Controls

| | Keyboard | Gamepad |
|---|---|---|
| Throttle / brake | W / S (arrows) | right / left trigger |
| Reverse | hold brake at a stop | hold left trigger at a stop |
| Steer | A / D (arrows) | left stick |
| Handbrake | Space | A (south) or right bumper |
| Reset onto wheels | R | Y (north) or Select |
| Camera (chase, far, hood) | C | |
| Force gizmos | G | |
| Tuning panel / telemetry | F1 / F2 | |
| Circuit / proving ground | T | |
| Let the bot drive | B | |
| Record a drive / replay it | F5 / F6 | |
| Mute | M | |

## Tuning

Every number of the car is a slider on the tuning panel (F1), and the
change applies immediately. Save the result as a preset; presets are RON
files in `presets/`, and the panel lists them for loading. `sports.ron` is
written from the code's defaults when missing.

The car model (`src/car.rs`): four ray-cast wheels with spring, damper
(softer in bump than in rebound), anti-roll bar and a bump stop that soaks
up a landing instead of springing the car back up; tyre side force from
slip angle with a peak and a gentle fall-off; friction circle; engine
torque curve and automatic gearbox; drag and downforce. On top, the arcade layer, each part with its own slider:
- steering that asks for a turn, not a wheel angle: half stick is half
  the tightest turn the tyres can hold, at any speed; the wheels follow
  the stick a little slower the faster the car goes
- countersteer assist
- yaw stability that holds the car to the turn the stick asks for, and
  body-slip stability that catches a slow spin
- handbrake
- drift assist that holds the slip angle the stick asks for, and keeps
  speed while drifting
- extra gravity
- self-levelling in the air

## Feel

Sound is synthesised from the car's state, nothing is loaded: engine from
the revs and throttle, tyre squeal from sliding, wind and road from speed,
thumps on bump-stop hits, crunch and scrape on walls. Pitch and volume are
on the tuning panel. Skid marks and smoke come from sliding tyres; the
camera shakes on knocks; the visual body leans a little more than the
physics does; motion blur; the gamepad rumbles with sliding and knocks.

Walls are glanced off: a hit costs speed by how steep it is and turns the
car along the wall instead of spinning it.

## Checks without a window

```sh
RACING_SCREENSHOT=out.png RACING_SHOT_AFTER=5 RACING_DRIVE="throttle=0.8,steer=0.6" RACING_GIZMOS=1 cargo run
```

`RACING_PANEL=1` opens both panels. `RACING_DRIVE=bot` lets the bot drive,
`RACING_REPLAY=replays/drift-demo.ron` plays a recording, `RACING_SOUND=off`
keeps it quiet (screenshot runs are always quiet). `RACING_START=-110,-20` starts the car
at that x,z instead, here in front of the jump.

`RACING_FPS=1` prints frames per second, the worst frame and the CPU time
spent in physics, once a second.

**Stutter to ~8 fps after 15–40 s?** Watch the `cpu … MHz` column of
`RACING_FPS=1`. If it drops to about 200 MHz, the laptop's firmware is
clamping the CPU because the charger can't supply what the CPU and the
discrete Radeon draw together. A USB-C charger that negotiates only 9 V
(about 30 W, see `/sys/class/power_supply/ucsi-*/voltage_max`) does
that. Use a 65 W (20 V) charger, or render on the Intel GPU:
`WGPU_ADAPTER_NAME=intel cargo run`.
