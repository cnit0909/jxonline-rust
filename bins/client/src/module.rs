//! Windows that a pack can switch on and off. Each one is a Bevy plugin with its own systems.
//!
//! A plugin adds its systems to a [`ClientSet`], and to the schedules [`EnterGame`], [`LeaveGame`]
//! and [`ServerLine`]. The module that is off has no systems, so its buttons and keys do nothing.

use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;

/// The parts of a frame in `Update`. From `Pointer` to `Draw` they run in this order.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClientSet {
    /// The screens before the game, and the lines of the server.
    Net,
    /// Which window has the mouse.
    Pointer,
    /// Each window reads the mouse and the keys.
    Input,
    /// The player acts in the world.
    Act,
    /// The place of the windows.
    Sync,
    /// Each window shows its state.
    Draw,
}

/// Runs once when the player comes into the game: a window spawns its nodes.
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct EnterGame;

/// Runs once when the player goes back to the login screen: a window forgets its state.
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct LeaveGame;

/// Reads lines of the server up to the first one that belongs to a module, and gives it that line.
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ServerLine;

/// The lines of the server that belong to a module, by their first word.
#[derive(Resource, Default)]
pub struct ModuleLines {
    words: Vec<(&'static str, &'static str)>,
    line: Option<(&'static str, String)>,
}

impl ModuleLines {
    /// True when the line belongs to a module. The caller then stops, so that the module reads it
    /// before the lines that follow.
    pub fn take(&mut self, line: &str) -> bool {
        let first = line.split(' ').next().unwrap_or_default();
        let owner = self.words.iter().find(|(word, _)| *word == first);
        self.line = owner.map(|(_, module)| (*module, line.to_string()));
        self.line.is_some()
    }

    /// The line that `module` has to read now.
    pub fn of(&self, module: &str) -> Option<&str> {
        self.line.as_ref().filter(|(owner, _)| *owner == module).map(|(_, line)| line.as_str())
    }
}

/// Reads all lines that came from the server, in their order.
pub fn read_server(world: &mut World) {
    loop {
        world.run_schedule(ServerLine);
        if world.resource_mut::<ModuleLines>().line.take().is_none() {
            return;
        }
    }
}

/// Which modules are on.
#[derive(Resource, Clone, Debug, Default)]
pub struct ModulesOn(Vec<String>);

impl ModulesOn {
    pub fn has(&self, module: &str) -> bool {
        self.0.iter().any(|id| id == module)
    }

    #[cfg(test)]
    pub fn of(ids: &[&str]) -> Self {
        Self(ids.iter().map(|id| id.to_string()).collect())
    }
}

type AddWindow = fn(&mut App);

/// Every module that has a window.
const WINDOWS: [(&str, AddWindow); 6] = [
    (crate::rank_ui::ID, crate::rank_ui::plugin),
    (crate::trade_ui::ID, crate::trade_ui::plugin),
    (crate::enchase_ui::ID, crate::enchase_ui::plugin),
    (crate::quest_ui::ID, crate::quest_ui::plugin),
    (crate::companion_ui::ID, crate::companion_ui::plugin),
    (crate::activity_ui::ID, crate::activity_ui::plugin),
];

/// Adds the frame for the modules, and the windows of the modules that are on.
/// The original game, without a pack, has all of them.
pub fn add_modules(app: &mut App, pack: Option<&[String]>) {
    let on = match pack {
        Some(ids) => ids.to_vec(),
        None => WINDOWS.iter().map(|(id, _)| id.to_string()).collect(),
    };
    let on = ModulesOn(on);
    use ClientSet::*;
    app.init_resource::<ModuleLines>()
        .init_schedule(EnterGame)
        .init_schedule(LeaveGame)
        .init_schedule(ServerLine)
        .configure_sets(Update, (Pointer, Input, Act, Sync, Draw).chain());
    for (_, add) in WINDOWS.iter().filter(|(id, _)| on.has(id)) {
        add(app);
    }
    app.insert_resource(on);
}

/// Gives the lines that start with one of `words` to `module`.
pub fn add_lines(app: &mut App, module: &'static str, words: &[&'static str]) {
    let mut lines = app.world_mut().resource_mut::<ModuleLines>();
    lines.words.extend(words.iter().map(|word| (*word, module)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource, Default)]
    struct Log(Vec<String>);

    #[derive(Resource)]
    struct Incoming(std::vec::IntoIter<&'static str>);

    fn engine(mut incoming: ResMut<Incoming>, mut lines: ResMut<ModuleLines>, mut log: ResMut<Log>) {
        while let Some(line) = incoming.0.next() {
            if lines.take(line) {
                return;
            }
            log.0.push(format!("engine {line}"));
        }
    }

    fn window(lines: Res<ModuleLines>, mut log: ResMut<Log>) {
        if let Some(line) = lines.of("window") {
            log.0.push(format!("window {line}"));
        }
    }

    #[test]
    fn a_module_reads_its_line_between_the_lines_of_the_engine() {
        let mut app = App::new();
        add_modules(&mut app, Some(&[]));
        add_lines(&mut app, "window", &["show", "hide"]);
        app.init_resource::<Log>()
            .insert_resource(Incoming(vec!["stat 1", "show a", "hide", "showing b", "stat 2", "show c"].into_iter()))
            .add_systems(ServerLine, (engine, window).chain());
        read_server(app.world_mut());
        let log = &app.world().resource::<Log>().0;
        assert_eq!(
            log[..],
            ["engine stat 1", "window show a", "window hide", "engine showing b", "engine stat 2", "window show c"]
        );
    }

    #[test]
    fn a_module_that_is_off_leaves_nothing() {
        let line = "ladder_open 1";
        let mut app = App::new();
        add_modules(&mut app, Some(&["trade".to_string()]));
        assert!(!app.world().contains_resource::<crate::rank_ui::RankState>());
        assert!(!app.world_mut().resource_mut::<ModuleLines>().take(line));

        let mut app = App::new();
        add_modules(&mut app, None);
        assert!(app.world().contains_resource::<crate::rank_ui::RankState>());
        assert!(app.world_mut().resource_mut::<ModuleLines>().take(line));
    }

    #[test]
    fn the_pack_of_the_original_game_has_every_window() {
        let pack = jx_data::Pack::open(jx_data::original_pack_dir()).unwrap();
        for (id, _) in WINDOWS {
            assert!(pack.modules.iter().any(|module| module == id), "{id}");
        }
    }
}
