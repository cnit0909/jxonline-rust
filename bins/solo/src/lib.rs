//! A game for one player: the window, the world and the saves are in one program. Nothing opens a
//! port, and there is no password.

use std::error::Error;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

use bishop::client_session;
use bishop::state::BishopState;
use client::{Link, LocalGame};
use gameserver::local::LocalServer;
use goddess::store::RoleStore;
use jx_data::Pack;
use jx_role::net::{wire, Wire};
use jx_role::{BishopToGs, GoddessClient};

const ACCOUNT: &str = "solo";
const GATEWAY: &str = "gateway";

/// The gateway and the world of one player, with the saves in a folder.
pub struct Game {
    server: Arc<LocalServer>,
    gateway: Arc<BishopState>,
}

impl Game {
    /// `data` is the server data of the original game, under the layers of the pack.
    pub fn open(data: &Path, pack: Pack, saves: &Path) -> Result<Self, Box<dyn Error>> {
        let mut store = RoleStore::open(saves).map_err(|err| format!("{}: {err}", saves.display()))?;
        store.add_local_account(ACCOUNT)?;
        store.update_world_ranking();
        store.update_ladder();
        let store = Arc::new(Mutex::new(store));
        let client = || {
            let store = Arc::clone(&store);
            GoddessClient::local(ACCOUNT, move |request| store.lock().expect("saves").handle(request))
        };

        let server = LocalServer::start(data.to_string_lossy().into_owned(), pack, client());
        let mut gateway = BishopState::new(Arc::new(client()));
        gateway.only_account = Some(ACCOUNT.into());
        let gateway = Arc::new(gateway);
        let (tx, permits) = mpsc::channel();
        gateway.register_gs(ACCOUNT.into(), "world".into(), 0, Vec::new(), 1, tx);
        let (permitting, state) = (Arc::clone(&server), Arc::clone(&gateway));
        thread::spawn(move || {
            for permit in permits {
                if let BishopToGs::PermitPlayerLogin { token, account, role, .. } = permit {
                    permitting.permit(token.clone(), account, role);
                    state.resolve_permit(&token, true, None);
                }
            }
        });
        Ok(Self { server, gateway })
    }

    /// Opens a connection to the gateway or to the world.
    pub fn connect(&self, address: &str) -> std::io::Result<Wire> {
        if address != GATEWAY {
            return self.server.connect().map_err(std::io::Error::other);
        }
        // The gateway shows the characters after the last one is saved.
        self.server.wait_for_session();
        let (player, end) = wire();
        let state = Arc::clone(&self.gateway);
        thread::spawn(move || client_session::session(end.reader, end.writer, &state, IpAddr::V4(Ipv4Addr::LOCALHOST)));
        Ok(player)
    }

    /// Saves the character and stops the world.
    pub fn close(&self) {
        self.server.stop();
    }
}

/// Opens the window, and returns when the player closes it. `data` has the folders `client` and
/// `server` of the original game.
pub fn run(data: PathBuf, pack_dir: PathBuf) -> Result<(), Box<dyn Error>> {
    let pack = Pack::open(&pack_dir)?;
    let saves = saves_dir(&pack.id).ok_or("no folder for the saves: HOME is not set")?;
    println!("saves {}", saves.display());
    let game = Arc::new(Game::open(&data.join("server"), Pack::open(&pack_dir)?, &saves)?);
    let closing = Arc::clone(&game);
    let local = LocalGame {
        gateway: GATEWAY.into(),
        connect: Box::new(move |address| game.connect(address).map(Link::from)),
        leave: Box::new(move || closing.close()),
    };
    client::run_local(data.join("client"), pack, local);
    Ok(())
}

/// The folder for the saves of a pack, in the user data folder of the system.
fn saves_dir(pack: &str) -> Option<PathBuf> {
    let dir = |key: &str| std::env::var_os(key).filter(|v| !v.is_empty()).map(PathBuf::from);
    let user_data = if cfg!(windows) {
        dir("APPDATA")
    } else if cfg!(target_os = "macos") {
        dir("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        dir("XDG_DATA_HOME").or_else(|| dir("HOME").map(|home| home.join(".local/share")))
    };
    user_data.map(|dir| dir.join("jxonline").join("saves").join(pack))
}

#[cfg(test)]
mod tests;
