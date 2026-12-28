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

impl Player {
    /// The person or the monster of this kind with the least life left: number and place.
    fn weakest(&mut self, kind: &str) -> Option<(String, i32, i32)> {
        let answer = self.ask("npcs");
        let npcs = answer.iter().map(|line| line.split(' ').collect::<Vec<_>>()).filter(|npc| npc[0] == "npc" && npc[6] == kind);
        let number = |text: &str| text.parse::<i32>().unwrap();
        let weakest = npcs.min_by_key(|npc| number(npc[8]))?;
        Some((weakest[1].to_string(), number(weakest[2]), number(weakest[3])))
    }

    fn talk(&mut self) -> String {
        let (person, x, y) = self.weakest("3").expect("the person is near");
        self.walk(x, y);
        self.ask(&format!("talk {person}")).join("\n")
    }

    /// Walks to a place in small steps, as the window does.
    fn walk(&mut self, x: i32, y: i32) {
        for _ in 0..400 {
            let place = self.ask(&format!("move {x} {y} run")).pop().unwrap();
            let at: Vec<i32> = place.split(' ').skip(2).filter_map(|n| n.parse().ok()).collect();
            if at[..] == [x, y] {
                return;
            }
            let step = |from: i32, to: i32| from + (to - from).clamp(-24, 24);
            self.ask(&format!("move {} {} run", step(at[0], x), step(at[1], y)));
            thread::sleep(std::time::Duration::from_millis(60));
        }
        panic!("the way to {x} {y} is closed");
    }
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn the_quest_of_the_sample_pack_is_done_and_stays_done() {
    let folder = Folder::new("sample");
    let open = || Game::open(&repo("data/server"), Pack::open(repo("packs/sample")).unwrap(), &folder.0.join("saves")).unwrap();
    let game = open();
    Player::at(&game, GATEWAY).ask_after_login("create Binh 1 0 53");
    let (mut player, entered) = enter(&game, "Binh");
    assert!(entered.starts_with("ok Binh 175 "), "{entered}");

    let asked = player.talk();
    assert!(asked.contains("ruộng khoai") && asked.contains("dlg_opt 0 Để cháu lo!"), "{asked}");
    player.ask("choose 0");
    assert!(player.talk().contains("0/3"));
    // An open window keeps the player in place.
    player.ask("choose 0");

    // Straight north: a tree is on the direct way.
    player.walk(1666 * 32, 3152 * 32);
    let mut hits = Vec::new();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(180);
    while !hits.iter().any(|line: &String| line.contains("Heo rừng: 3/3")) {
        assert!(std::time::Instant::now() < end, "the monsters stay alive: {hits:?}");
        if let Some((monster, x, y)) = player.weakest("0") {
            player.walk(x, y);
            hits.extend(player.ask(&format!("attack {monster}")));
        }
        thread::sleep(std::time::Duration::from_millis(100));
    }
    player.walk(1666 * 32, 3152 * 32);
    player.walk(1666 * 32, 3170 * 32);
    assert!(player.talk().contains("Cháu cầm lấy ít bạc này"));
    game.close();

    let game = open();
    let (mut player, _) = enter(&game, "Binh");
    assert!(player.talk().contains("được mùa khoai"));
}
