# Fahrgefühl

A proof of concept for arcade-sim driving that feels good (see `POC.md`):
Bevy 0.20, avian3d for rigid bodies and collisions, our own ray-cast car
model on top. Keyboard, mouse and gamepad.

```sh
cargo run                         # play; loads presets/sports.ron (optimised as it is, no --release needed)
cargo run -- presets/other.ron    # drive another preset
cargo run -- bench                # scripted manoeuvres, no window: the numbers to tune against
RACING_TRACE=drift cargo run -- bench   # …and print one manoeuvre (drift, flick, liftoff) every 0.1 s
cargo run -- bench-jump           # only the landings: drops, the ramp, the humps
RACING_TRACE=jump cargo run -- bench-jump   # …every step of each landing (or humps: the run at 50 km/h)
cargo run -- bench-wall           # only the walls: glancing off, leaning on them
cargo run -- bench-race           # races headless: finishing order, contacts, the cost of six cars
cargo run -- bench-race-cost      # what the physics of six cars costs a step
cargo run -- bench-brake          # full brakes, straight and in a turn: distance, g, how far it turns
cargo run -- bench-steer          # steering steps at speed: response, overshoot, letting go
cargo run -- bench-lap            # the bot drives three laps of the circuit: lap times to compare tunings
cargo run -- bench-lap bergpass   # …of another one
cargo run -- bench-replay replays/drift-demo.ron [preset.ron]   # a recorded drive, headless
```

![Racing in the afternoon](docs/afternoon.jpg)

| | |
|---|---|
| ![Sunset](docs/sunset.jpg) | ![Rain](docs/rain.jpg) |

![A race at night](docs/night.jpg)

## Playing

The menu does with the keyboard alone, the mouse alone, or a gamepad alone,
and says at the bottom what to press on the one in use. The first page has the
kinds of drives, and beside each how it is set; each opens a page with only
what matters for it, on *Start*: Enter twice and one drives. Up and down
choose a row, left and right change it. A few choices are all in sight, and a
click takes one; for many (cities, ways) Enter or a click opens a list, where
one types a few letters, turns the wheel, or jumps from letter to letter with
the bumpers. Esc, B or a right click go back. The menus and the instruments are
drawn larger on a larger screen. A drive pauses when another window comes to
the front, except with the bot at the wheel.

There are:

- **Race**: five rivals, 1 to 9 laps, three strengths. They drive the same
  car with the same physics, look for a way past, leave room, and draft.
  A **cup** is one race on each of the five tracks, with points for every
  place: 10, 7, 5, 3, 2 and 1. Who wins gets fireworks,
  and the results come with cameras beside the road, as on television.
- **Time trial**: alone against the clock and the ghost of your best lap,
  which is kept in `saves/`.
- **Free drive**: the circuit alone; on the Heimring `T` switches to the
  proving ground (runway, wall, slalom, skidpad, humps, jump) and back.
- **Stadium**: football with cars, two against two, three minutes. The
  walls curve up from the pitch and can be driven on.
- **Playground**: a kicker over a row of buses, a ski-jump, a loop, a
  half-pipe, bowling, dominoes, bricks, barrels, wrecking balls.
- **Autobahn**: seventeen ways across Germany at a fifth of its size, some
  1900 km altogether, most of them from one border to the other: the A1
  from the Baltic to Saarbrücken, the A2 from the Dutch to the Polish
  border, the A3, A4, A5, A6, A7, A8, A9, A20, A24, A27, A31, A45, A61 and
  A96, and the first of them all, from Flensburg to Konstanz. Berlin,
  Hamburg, München, Köln, Frankfurt, Stuttgart, Leipzig, Dresden and the
  others lie on them where they do on the map, with hills, valley bridges,
  tunnels, junctions and limits of the real roads. The signs count the
  kilometres you really drive, and the map shows where you are. Its page in
  the menu has the way, the city to start from (or where you stopped), where
  to, and the time of day; from a way's last city it goes back.
  **The day goes by**, 24 hours in 48 minutes, with dawn, dusk, stars and a
  moon, and lights in the houses and on the cars; and **the weather
  changes**: fronts move across the country, clouds gather, it rains, the
  road gets wet, holds less, and dries again; some mornings there is fog.
  **Junctions** join them all: 54 crosses and triangles of the real map, by
  their real names, each with a way from everywhere to everywhere; and at
  some cities, and before every end, an exit to turn round. Take the lane
  on the right under the blue sign and follow the bend, 80 km/h is enough.
  The **navigation** leads from anywhere to any city: `N`, or X on the
  gamepad, (or the menu's *To*) opens the list, type a few letters, Enter. It says which exit to
  take, shows the way on the map, and finds another when you miss one. The
  bot (`B`) follows it, too.
  For driving at ease
  there is a **tempomat**: it keeps the speed you set, or the limit where
  that is lower, and slows down before the sign. The brake makes it wait,
  the throttle makes it go on. It does not brake for the cars ahead: `L`
  flashes at them, and whoever is slow in the left lane goes aside when there
  is room.

In the stadium and the playground the car can jump, and dash in the air.

**Cars break.** Every knock dents the body where it hit and costs some of
the car's health: a lamp goes out, a bent axle pulls to one side. Then it
steams, then it smokes and has less power, then it smokes black and
stutters. When nothing is left it burns, and five seconds later it blows up
and goes nowhere. `R` puts it back on the road as good as new. The rivals and
the others on the autobahn break the same way; football only leaves dents.
The numbers are at the top of `src/damage.rs`.

**Handling**: the same car can drive four ways. `H` (or right on the
gamepad's cross) goes to the next one at any moment, so two of them can be
compared in the same bend; it is in the menu under *Car*, and in the pause, too.

| | |
|---|---|
| Balanced | grips well, slides when asked |
| On rails | goes where you point it, never slides by itself |
| Loose | the tail comes round easily, made for drifting |
| Heavy | close to a real car: weight, roll, brake early |

Each has its own best laps. The numbers are in `src/handling.rs`, on top of
the preset the game was started with.

There are five circuits:

| | |
|---|---|
| Heimring | 2.6 km, a bit of everything |
| Hochoval | 2.4 km, two long straights and two banked bends |
| Bergpass | 4.0 km, 78 m up the mountain by hairpins and down again |
| Achterbahn | 2.4 km, a figure of eight on pillars, over itself |
| Kurvenkeller | 1.9 km, hardly a straight in it |

The Heimring is 2.6 km: a fast sweeper, a chicane, a hairpin, a crest and a
banked 180°, walls on both sides, three timed sectors. It can be driven on
a clear afternoon, at sunset, in the rain, which costs 14% of the grip, or at
night, under floodlights and a moon.

**Boost** is earned by drifting and by following closely (the word under
the bar turns to DRAFT), and burns for four seconds. **Drifts** score
points: more angle, more speed, and more the longer one lasts; touching a
wall loses the one you are in. Off the road there is grass, with less grip
and more drag, and the trees are solid.

Graphics can be set to low, medium or high. Medium takes about 12 to 14 ms
a frame on a Radeon 540 at 1280×720. On battery or a weak charger that card
runs at half its speed and everything takes about twice as long: low is
the setting for that. Choices are kept in `saves/settings.ron`.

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

### Ready-made builds

The [releases](https://github.com/fwilhe2/Fahrgefuehl/releases) have the game
for Linux, macOS and Windows, each for x86-64 and Arm. Unpack it and start it
from its own folder: `presets/` and `saves/` are looked for where it is
started.

```sh
cd fahrgefuehl-linux-x86_64 && ./fahrgefuehl
```

The Linux builds need glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40)
and a Vulkan driver. The builds are not signed. macOS refuses them until
`xattr -dr com.apple.quarantine fahrgefuehl-macos-arm64`; Windows warns, and
starts them after *More info*, *Run anyway*.

`.github/workflows/release.yml` makes them: push a tag, and a while later
there is a release.

```sh
git tag v0.1.0 && git push origin v0.1.0
```

Started by hand (*Actions*, *Release*, *Run workflow*) it builds the same
archives without releasing anything.

## Controls

| | Keyboard | Gamepad |
|---|---|---|
| Throttle / brake | W / S (arrows) | right / left trigger |
| Reverse | hold brake at a stop | hold left trigger at a stop |
| Steer | A / D (arrows) | left stick |
| Handbrake | Space | A (south) or right bumper |
| Boost | Shift | B (east) or left bumper |
| Look around: move the camera | mouse, a button held | right stick |
| Camera nearer, farther | mouse wheel | |
| Back on the road, repaired | R | Y (north) |
| Pause | Esc | Start |
| Menu: choose, take, back | arrows, Enter, Esc (or the mouse) | D-pad or stick, A, B |
| Full screen | F11 | |
| Camera (chase, far, hood) | C | Back (Select) |
| Jump, then dash (stadium, playground) | F, F again | X (west), again |
| Ball camera on and off (stadium) | V | D-pad up |
| Look back | Q (hold) | right stick (press) |
| Force gizmos | G | |
| Next handling | H | D-pad right |
| Navigation: where to? (autobahn) | N | X (west) |
| Flash the headlights: let me by (autobahn) | L | left stick (press) |
| Tempomat on and off (autobahn) | X | D-pad left |
| …its speed, 60 to 250 km/h | + / − (or Page up / down) | D-pad up / down |
| Tuning panel / telemetry | F1 / F2 | |
| Circuit / proving ground (Heimring) | T | |
| Let the bot drive | B | |
| Record a drive / replay it | F5 / F6 | |
| Mute | M | |

The gamepad is laid out for an Xbox 360 pad; others have the same buttons at
the same places, and the menus call them by what is printed on a PlayStation's
or Nintendo's. The bumpers do what A and B do, so in a bend the right thumb
can stay on the camera. The camera stays where the right stick or the mouse
puts it while the car stands (also in the pause, to look at the dents) and
comes back behind it a moment after one lets go while it drives.

*Photo* in the pause clears the screen of everything but the picture: the
camera goes round the car, nearer and farther, and Enter (A, or a click) keeps
what it sees in `saves/pictures/`.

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
thumps on bump-stop hits, crunch and scrape on walls, a low rush under
boost, and the nearest rival's engine from its side. In the rain one hears
drops on the car and spray from the tyres, and a tunnel's walls throw
everything back. A pause is silent. How loud it all is, the
settings say. Pitch and volume are
on the tuning panel. Skid marks and smoke come from sliding tyres, dust
from grass, spray from a wet road, sparks from walls, flames from the
exhaust under boost; the
camera shakes on knocks; the visual body leans a little more than the
physics does; motion blur; the gamepad rumbles with sliding and knocks.

Walls are glanced off: a hit costs speed by how steep it is and turns the
car along the wall instead of spinning it; leaning on one slides along it.

## Looks

Everything seen is made in code at startup; there are no model, texture or
sound files. The sky (`src/sky.rs`) is worked out into a cube map, and
blurred copies of it are the ambient light and the reflections. On the
autobahn hour and weather change all the time (`src/weather.rs`): there the
sky is a dome with its own shader (`src/sky.wesl`), and the blurred copies are
worked out anew every few seconds in the background. The land,
the road, the walls and all that stands by them are meshes built from the
circuit's centreline (`src/scenery.rs`, `src/roadside.rs`); the car is one
smooth surface over a few curves (`src/bodywork.rs`). What is on it (seams,
lamps, grille, windows, number plates, stripes) is painted into one picture
(`src/skin.rs`), not built: details finer than a pixel then fade in the
distance and don't flicker.

What the game changes in Bevy's shaders is in `src/changes.wesl`, each with
its reason. The first shadow map belongs to the player's car and moves along
with it; the others lie on grids that never move, so shadows keep still.

## Places, and how large they can be

`src/level.rs` changes one place for another. A circuit is a list of points
in `src/tracks.rs`: add an entry and it is in the menu, with its walls,
racing line, land and map.

Positions are 32-bit floats, exact to a millimetre up to about 8 km from the
origin; the land round a circuit is 7 km square. So a circuit fits as it
is, up to some 10 km of road.

The autobahn (`src/autobahn.rs`) is as long as one likes: its course is a
formula, pieces of 256 m are worked out in the background ahead of the car
and dropped behind it, and the world is moved back to the origin every few
kilometres, with the whole journey counted in 64 bits. `src/route.rs` has
the course, `src/country.rs` what the land looks like in each region,
`src/sights.rs` what stands out in it.

A slip road (`src/junction.rs`, `src/slips.rs`) leaves the road and goes
round a covered bend that is the same everywhere. In its middle, where one
sees neither end, the car goes from the one way's world into the other's.
`src/navi.rs` finds the way over them. Which ways meet where is in
`data/junctions.ron`; where a bridge or a tunnel is in the way there, the
game moves the junction a little.

What is at which kilometre is data: `data/flensburg-konstanz.ron` is made by
hand; `data/autobahnen.ron` comes from real maps: `python3
tools/autobahnen.py CACHE` fetches them into the folder CACHE and works out
every way's cities, course, heights, limits, bridges, tunnels, cameras and
junctions. To add a way, add a line to the list in it. One kilometre in the
game stands for five; the bends are the game's own, the real ones would be
far too tight at that scale.

The roads, places, limits and junctions are © OpenStreetMap contributors,
under the [Open Database License](https://opendatacommons.org/licenses/odbl/1-0/),
and so are the two generated files and `data/junctions.ron`. The game says so, too:
under the map, and in the menu under *Credits*. The heights are from EU-DEM (Copernicus
data and information funded by the European Union), read through
opentopodata.org; the border is from Natural Earth (public domain).

## Checks without a window

```sh
RACING_SCREENSHOT=out.png RACING_SHOT_AFTER=5 RACING_DRIVE="throttle=0.8,steer=0.6" RACING_GIZMOS=1 cargo run
```

Several times (`RACING_SHOT_AFTER=5,8,12`) give several pictures.
`RACING_TOUR=dir` parks the car at the same nine places every time, takes
a picture of each and prints what it costs the GPU. `RACING_KM=94`
starts that far down the autobahn, `RACING_WAY=a2` on another one (`a7-a81` is
the first), `RACING_TO=KÖLN` with the navigation on, `RACING_HOUR=21.5` at that time, `RACING_DAMAGE=0.3` with a car that
has so much health left (0: it burns), `RACING_WEATHER=rain` (`clear`,
`cloudy`, `overcast`, `storm`, `fog`) in weather that stays; `RACING_HANDLING=loose` with another
handling. `RACING_MODE=race`
(`trial`, `free`, `menu`) says what to start, `RACING_LEVEL=bergpass` (any
circuit, `playground`, `stadium`, `autobahn`) where, `RACING_MOOD=night`, `RACING_CUP=1` and
`RACING_QUALITY=low` how it looks, for that run only; `RACING_NO_HUD=1`
hides the instruments. `RACING_KEYS="1:Enter,9:KeyW+30"`
presses keys at those seconds, to walk through menus and races from a
script.

`RACING_PANEL=1` opens both panels. `RACING_DRIVE=bot` lets the bot drive,
`RACING_REPLAY=replays/drift-demo.ron` plays a recording, `RACING_SOUND=off`
keeps it quiet (screenshot runs are always quiet). `RACING_START=-110,-20` starts the car
at that x,z instead, here in front of the jump.
`RACING_EYE=x,y,z,x,y,z` puts the camera at the first place, looking at
the second; `RACING_EYE=-2.6,1.3,-4.6` rides along there beside the car.

`RACING_FPS=1` prints frames per second, the worst frame and the CPU time
spent in physics, once a second.

To look for flicker: `RACING_STEP=60` makes every frame a 60th of a second
long, however long it took (`60,30` takes turns), and `RACING_GLIDE=300` lets
all cars glide along the road at one speed from 300 m past the line, the
camera with them. What changes on a car from one picture to the next is
flicker. `RACING_STOPS=2,3` takes only those places of the tour.
`RACING_LOOK="sun=1.2,exposure=0.2,contrast=1.1"` tries other light and
colours, `RACING_SHADERS=file` other shader changes than those in
`src/changes.wesl`, both without a build.

**"DeviceLost" and the game quits?** The graphics chip hung. `src/shaders.rs`
keeps Bevy's shaders short enough for Intel's driver, which otherwise does
that. To test on a laptop's Intel chip: `WGPU_ADAPTER_NAME=intel cargo run`.

**Stutter to ~8 fps after 15–40 s?** Watch the `cpu … MHz` column of
`RACING_FPS=1`. If it drops to about 200 MHz, the laptop's firmware is
clamping the CPU because the charger can't supply what the CPU and the
discrete Radeon draw together. A USB-C charger that negotiates only 9 V
(about 30 W, see `/sys/class/power_supply/ucsi-*/voltage_max`) does
that. Use a 65 W (20 V) charger, or render on the Intel GPU:
`WGPU_ADAPTER_NAME=intel cargo run`. Lower graphics quality draws less, too.

## Licence

The game is under the [MIT licence](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE), whichever you like better. The map data
in `data/` is not: see the end of *Places, and how large they can be*.
