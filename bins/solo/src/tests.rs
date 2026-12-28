use super::*;
use std::io::{BufRead, BufReader, Write};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("jx-solo-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// The original game with only map 53, so that it starts fast.
    fn pack(&self) -> Pack {
        let base = std::path::absolute(repo("packs/jx")).unwrap();
        let maps = self.0.join("p/server/maps");
        std::fs::create_dir_all(&maps).unwrap();
        std::fs::write(maps.join("WorldSet.ini"), "[Init]\nCount=1\n\n[World]\nWorld00=53\n").unwrap();
        #[cfg(unix)]
        let _ = std::os::unix::fs::symlink(base, self.0.join("jx"));
        let manifest = r#"{"id": "p", "name": "P", "base": "jx", "start": {"map": 53}, "server": ["server"]}"#;
        std::fs::write(self.0.join("p/pack.json"), manifest).unwrap();
        Pack::open(self.0.join("p")).unwrap()
    }

    fn open(&self) -> Game {
        Game::open(&repo("data/server"), self.pack(), &self.0.join("saves")).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn repo(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)
}

struct Player {
    writer: jx_role::net::WireWriter,
    reader: BufReader<jx_role::net::WireReader>,
}

impl Player {
    fn at(game: &Game, address: &str) -> Self {
        let wire = game.connect(address).unwrap();
        Self { writer: wire.writer, reader: BufReader::new(wire.reader) }
    }

    /// Sends a line, and reads up to the `ok` or `fail` that answers it.
    fn ask(&mut self, line: &str) -> Vec<String> {
        writeln!(self.writer, "{line}").unwrap();
        let mut answer = Vec::new();
        loop {
            let mut line = String::new();
            assert_ne!(self.reader.read_line(&mut line).unwrap(), 0, "the connection has ended: {answer:?}");
            let line = line.trim_end().to_string();
            let last = line.starts_with("ok ") || line.starts_with("fail");
            answer.push(line);
            if last {
                return answer;
            }
        }
    }
}

/// Goes from the gateway into the world.
fn enter(game: &Game, name: &str) -> (Player, String) {
    let answer = Player::at(game, GATEWAY).ask_after_login(&format!("select {name}"));
    let handoff: Vec<&str> = answer[0].split(' ').collect();
    assert_eq!((handoff[0], handoff[3]), ("handoff", name), "{answer:?}");
    let mut player = Player::at(game, handoff[1]);
    let entered = player.ask(&format!("token {}", handoff[2])).pop().unwrap();
    (player, entered)
}

impl Player {
    fn ask_after_login(mut self, line: &str) -> Vec<String> {
        assert!(self.ask("login").last().unwrap().starts_with("ok login existing "));
        self.ask(line)
    }
}

#[test]
#[cfg(unix)]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn one_program_makes_a_character_plays_it_and_keeps_it() {
    let folder = Folder::new("play");
    let game = folder.open();
    let created = Player::at(&game, GATEWAY).ask_after_login("create Binh 1 0 53");
    assert_eq!(created.last().unwrap(), "ok create Binh");

    let (mut player, entered) = enter(&game, "Binh");
    assert!(entered.starts_with("ok Binh 53 "), "{entered}");
    assert_eq!(player.ask("save").last().unwrap(), "ok save");

    // The player goes back to the choice of a character, and comes in again at once.
    writeln!(player.writer, "quit").unwrap();
    drop(player);
    let (_player, entered) = enter(&game, "Binh");
    assert!(entered.starts_with("ok Binh 53 "), "{entered}");

    // The window closes while the character is in the world.
    let role = folder.0.join("saves/roles");
    let saved = || std::fs::read_dir(&role).unwrap().map(|file| file.unwrap().path()).find(|p| p.extension().is_some_and(|e| e == "json"));
    std::fs::remove_file(saved().unwrap()).unwrap();
    game.close();
    game.close();
    assert!(saved().is_some(), "the character is saved before the program ends");
    assert!(game.connect("world").is_err(), "the game is closed");

    let again = folder.open();
    let roles = Player::at(&again, GATEWAY).ask("login");
    assert!(roles[0].starts_with("role Binh 1 0 "), "{roles:?}");
    assert_eq!(roles[1], "ok login existing 1");
}

/// The window opens, and the player reads why the game does not run.
#[test]
fn a_game_without_data_says_so_when_the_player_comes_in() {
    let folder = Folder::new("empty");
    std::fs::create_dir_all(folder.0.join("p")).unwrap();
    std::fs::write(folder.0.join("p/pack.json"), r#"{"id": "p", "name": "P", "start": {"map": 1}}"#).unwrap();
    let pack = Pack::open(folder.0.join("p")).unwrap();
    let game = Game::open(&folder.0.join("nothing"), pack, &folder.0.join("saves")).unwrap();
    assert_eq!(Player::at(&game, GATEWAY).ask("login"), ["ok login existing 0"]);
    assert!(game.connect("world").is_err());
}

#[test]
fn each_pack_has_its_own_saves() {
    let (jx, sample) = (saves_dir("jx").unwrap(), saves_dir("sample").unwrap());
    assert_ne!(jx, sample);
    assert!(jx.ends_with("jxonline/saves/jx") && !jx.to_string_lossy().contains("roledb"));
}
