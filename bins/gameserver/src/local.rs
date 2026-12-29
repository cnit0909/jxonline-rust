//! The world of a game for one player. It runs in the program of that player, without a port.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use jx_data::Pack;
use jx_role::net::Wire;
use jx_role::GoddessClient;

use crate::listen::Running;

/// The main thread of the online server has this stack too. The scripts of the game need it.
pub(crate) const STACK: usize = 8 * 1024 * 1024;

enum State {
    /// The data is not read yet.
    Loading,
    Running(Running),
    Failed(String),
    Stopped,
}

pub struct LocalServer {
    state: Mutex<State>,
    changed: Condvar,
    /// Token of a character that may come in: account and name.
    permits: Mutex<HashMap<String, (String, String)>>,
    /// The session of the player. There is at most one.
    session: Mutex<Option<JoinHandle<()>>>,
}

impl LocalServer {
    /// Reads the data of the pack in the background, and then runs the world.
    pub fn start(data: String, pack: Pack, store: GoddessClient) -> Arc<Self> {
        Self::start_with(move || {
            let (root, start, only_maps, modules) = crate::open_pack(&data, pack).map_err(|err| err.to_string())?;
            let (slots, player_tables) = crate::find_maps(&root, only_maps.as_deref());
            let (maps, late) = if modules.need_all_maps() {
                (crate::load_maps(&root, &slots), None)
            } else {
                (slots.iter().filter_map(crate::region::closed_map).collect(), Some(slots))
            };
            if maps.is_empty() {
                return Err(format!("no map in {data}"));
            }
            Ok(Running::new(root, &maps, late, start, modules, player_tables, store))
        })
    }

    pub(crate) fn start_with(load: impl FnOnce() -> Result<Running, String> + Send + 'static) -> Arc<Self> {
        let server = Arc::new(Self {
            state: Mutex::new(State::Loading),
            changed: Condvar::new(),
            permits: Default::default(),
            session: Default::default(),
        });
        let in_background = Arc::clone(&server);
        let run = move || {
            let state = match load() {
                Ok(running) => State::Running(running),
                Err(err) => {
                    eprintln!("gameserver: {err}");
                    State::Failed(err)
                }
            };
            let mut now = in_background.state.lock().expect("local state");
            // The player can close the game before the data is read.
            if matches!(*now, State::Loading) {
                *now = state;
            }
            in_background.changed.notify_all();
        };
        thread::Builder::new().stack_size(STACK).spawn(run).expect("thread of the world");
        server
    }

    /// Lets this character come in with the token.
    pub fn permit(&self, token: String, account: String, role: String) {
        self.permits.lock().expect("permits").insert(token, (account, role));
    }

    /// Waits until the last session has ended, and its character is saved. The end of the game
    /// saves the character too, and then a session can stay open.
    pub fn wait_for_session(&self) {
        if matches!(*self.state.lock().expect("local state"), State::Stopped) {
            return;
        }
        let last = self.session.lock().expect("local session").take();
        if let Some(last) = last {
            let _ = last.join();
        }
    }

    /// Opens a session. Waits until the world runs.
    pub fn connect(&self) -> Result<Wire, String> {
        self.wait_for_session();
        let state = self.state.lock().expect("local state");
        let state = self.changed.wait_while(state, |state| matches!(state, State::Loading)).expect("local state");
        match &*state {
            State::Running(running) => {
                running.add_tickets(self.permits.lock().expect("permits").drain());
                let (player, session) = running.connect();
                *self.session.lock().expect("local session") = Some(session);
                Ok(player)
            }
            State::Failed(err) => Err(err.clone()),
            State::Loading | State::Stopped => Err("the game is closed".into()),
        }
    }

    /// Stops the world and saves the character. A second call does nothing.
    pub fn stop(&self) {
        let state = std::mem::replace(&mut *self.state.lock().expect("local state"), State::Stopped);
        self.changed.notify_all();
        if let State::Running(running) = state {
            running.stop();
        }
    }
}
