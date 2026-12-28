//! One player session over each kind of connection.

use super::super::*;
use crate::bishop_link::PendingTicket;

const LINES: &str = "stats\nlogin a b\ntoken nobody\ntoken T\nstats\nskills\ninv\nnothing\nquit\nstats\n";

/// Plays [`LINES`] over the connection that `connect` opens, and gives all that the server sent.
fn play(name: &str, connect: impl FnOnce(Arc<World>) -> Box<dyn Read>) -> String {
    let dir = std::env::temp_dir().join(format!("jx-session-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("config.json");
    std::fs::write(&config, r#"{"enabled": false}"#).unwrap();
    let world = Arc::new(new_simbot_test_world(crate::module::simbot::SimbotHost::from_config_path(config)));
    let expires_at = Instant::now() + Duration::from_secs(60);
    let ticket = PendingTicket { account: "an".into(), role: "An".into(), expires_at };
    world.tickets.lock().unwrap().insert("T".into(), ticket);

    let mut answers = String::new();
    connect(Arc::clone(&world)).read_to_string(&mut answers).unwrap();
    std::fs::remove_dir_all(dir).unwrap();

    assert!(world.push_txs.lock().unwrap().is_empty(), "{name}: the session has ended");
    assert!(world.accounts.lock().unwrap()["an"].role.is_none(), "{name}: the character has left the world");
    answers
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn a_session_in_memory_answers_the_same_as_over_tcp() {
    let tcp = play("tcp", |world| {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut player = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        player.write_all(LINES.as_bytes()).unwrap();
        tcp_session(stream, world).unwrap();
        Box::new(player)
    });
    let memory = play("memory", |world| {
        let (mut player, server) = wire();
        player.writer.write_all(LINES.as_bytes()).unwrap();
        session(server.reader, server.writer, world).unwrap();
        Box::new(player.reader)
    });
    assert_eq!(memory, tcp);
    assert!(memory.starts_with("fail"), "no character yet: {memory}");
    for line in ["fail use_gateway", "fail invalid_token", "ok An ", "inv_end", "fail unknown", "bye"] {
        assert!(memory.contains(line), "{line} in {memory}");
    }
    assert!(memory.ends_with("bye\n"), "nothing after the end");
}

/// The player closes the game without a word.
#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn a_closed_connection_ends_the_session() {
    play("closed", |world| {
        let (mut player, server) = wire();
        player.writer.write_all(b"token T\n").unwrap();
        drop(player.writer);
        session(server.reader, server.writer, world).unwrap();
        Box::new(player.reader)
    });
}
