//! Taking pictures: from the pause, with nothing written over the picture.
//! The camera goes round the car, nearer and farther (see [`crate::view`]);
//! what is taken is kept in `saves/pictures/`, or where `RACING_PICTURES`
//! says.

use std::path::{Path, PathBuf};

use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
};

use crate::{
    game::{Game, Mode},
    hand::{Asked, Hand, under},
    menu::{self, SOLID, hints},
};

/// While it is on, the pause's menu and the instruments are not there.
#[derive(Resource)]
pub struct Photo {
    pub on: bool,
    /// Frames until the words are back: they are not to be in the picture.
    wait: u32,
    /// What became of the last one.
    said: String,
    folder: PathBuf,
}

impl Default for Photo {
    fn default() -> Self {
        Self { on: false, wait: 0, said: String::new(), folder: std::env::var_os("RACING_PICTURES").map_or("saves/pictures".into(), PathBuf::from) }
    }
}

/// From the frame without words to the one with them again: what is drawn
/// comes on the screen a little later.
const BLANK: u32 = 6;

pub struct PhotoPlugin;

impl Plugin for PhotoPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Photo>().add_systems(Update, (take.before(menu::choose), words));
    }
}

/// What the mouse can click.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
enum Spot {
    Take,
    Back,
}

/// The first name nothing has yet.
fn free(folder: &Path) -> PathBuf {
    (1..).map(|n| folder.join(format!("fahrgefuehl-{n:03}.png"))).find(|p| !p.exists()).unwrap()
}

fn take(mut commands: Commands, mut photo: ResMut<Photo>, mut asked: ResMut<Asked>, game: Res<Game>, spots: Query<(&Spot, &ComputedNode, &UiGlobalTransform)>) {
    if !photo.on {
        return;
    }
    if !game.paused || game.mode == Mode::Menu {
        *photo = Photo::default();
        return;
    }
    // The right button drags the camera here, and goes nowhere.
    let (mut go, mut back) = (asked.go, (asked.back && asked.hand != Hand::Mouse) || asked.pause);
    if asked.click && let Some(spot) = asked.cursor.and_then(|c| under(c, &spots)) {
        (go, back) = (go || spot == Spot::Take, back || spot == Spot::Back);
    }
    // The pause's menu, which is still there behind, hears of nothing.
    asked.heard();
    if photo.wait > 0 {
        photo.wait -= 1;
        if photo.wait == BLANK / 2 {
            let path = free(&photo.folder);
            photo.said = match std::fs::create_dir_all(&photo.folder) {
                Ok(()) => format!("saved as {}", path.display()),
                Err(e) => format!("could not be saved: {e}"),
            };
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
        }
    } else if back {
        *photo = Photo::default();
    } else if go {
        photo.wait = BLANK;
    }
}

#[derive(Component)]
struct Root;

/// What to press, at the bottom; but not in the picture.
fn words(mut commands: Commands, photo: Res<Photo>, asked: Res<Asked>, roots: Query<Entity, With<Root>>, mut drawn: Local<String>) {
    let shown = photo.on && photo.wait == 0;
    let now = if shown { format!("{:?} {}", asked.hand, photo.said) } else { String::new() };
    if *drawn == now {
        return;
    }
    *drawn = now;
    for root in &roots {
        commands.entity(root).despawn();
    }
    if !shown {
        return;
    }
    let keys: Vec<(String, &str)> = match asked.hand {
        Hand::Keys => vec![("← → ↑ ↓".into(), "round it"), ("Page ↑ ↓".into(), "nearer, farther"), ("Enter".into(), "take it"), ("Esc".into(), "back")],
        Hand::Mouse => vec![("Drag".into(), "round it"), ("Wheel".into(), "nearer, farther")],
        Hand::Pad(make) => {
            let ([a, b, ..], [lb, rb, ..]) = (make.four(), make.shoulders());
            vec![("Right stick".into(), "round it"), (format!("{lb} {rb}"), "nearer, farther"), (a.into(), "take it"), (b.into(), "back")]
        }
    };
    let round = BorderRadius::all(px(6.0));
    commands
        .spawn((Root, Node { position_type: PositionType::Absolute, bottom: px(16.0), width: percent(100), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: px(8.0), ..default() }, GlobalZIndex(20)))
        .with_children(|root| {
            let text = |words: &str| (Text::new(words), TextFont { font_size: FontSize::Px(16.0), ..default() }, TextColor(Color::WHITE));
            if !photo.said.is_empty() {
                root.spawn(text(&photo.said)).insert(TextShadow { offset: Vec2::splat(1.5), color: Color::srgba(0.0, 0.0, 0.0, 0.8) });
            }
            root.spawn((Node { align_items: AlignItems::Center, padding: UiRect::axes(px(6.0), px(4.0)), border_radius: round, ..default() }, BackgroundColor(SOLID))).with_children(|panel| {
                hints(panel, &keys);
                // There to be clicked, for a mouse alone.
                if asked.hand == Hand::Mouse {
                    for (spot, name) in [(Spot::Take, "Take it"), (Spot::Back, "Back")] {
                        panel.spawn((spot, Node { padding: UiRect::axes(px(12.0), px(4.0)), margin: UiRect::right(px(6.0)), border_radius: round, ..default() }, BackgroundColor(crate::hud::UI_RED))).with_child(text(name));
                    }
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_taken_without_words_and_one_gets_back() {
        let folder = std::env::temp_dir().join(format!("fahrgefuehl-photo-{}", std::process::id()));
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).init_resource::<Asked>().insert_resource(Photo { on: true, folder: folder.clone(), ..default() }).insert_resource(Game { mode: Mode::Free, paused: true, ..default() });
        app.add_systems(Update, (take, words).chain());
        let roots = |app: &mut App| app.world_mut().query::<&Root>().iter(app.world()).count();
        app.update();
        assert_eq!(roots(&mut app), 1);
        app.world_mut().resource_mut::<Asked>().go = true;
        app.update();
        let mut taken = 0;
        for _ in 0..BLANK {
            // Without words from before it is taken until after.
            assert_eq!(roots(&mut app), 0);
            app.update();
            taken = app.world_mut().query::<&Screenshot>().iter(app.world()).count();
        }
        assert_eq!((roots(&mut app), taken), (1, 1));
        // The right button of a mouse drags the camera, no more.
        for (hand, on) in [(Hand::Mouse, true), (Hand::Keys, false)] {
            let mut asked = app.world_mut().resource_mut::<Asked>();
            (asked.hand, asked.back) = (hand, true);
            app.update();
            assert_eq!(app.world().resource::<Photo>().on, on);
        }
        let world = app.world();
        assert!(!world.resource::<Asked>().back && world.resource::<Game>().paused, "back in the pause, no further");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn no_picture_takes_the_place_of_another() {
        let folder = std::env::temp_dir().join(format!("fahrgefuehl-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for n in 1..=3 {
            let path = free(&folder);
            assert!(path.ends_with(format!("fahrgefuehl-{n:03}.png")));
            std::fs::write(path, "").unwrap();
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
