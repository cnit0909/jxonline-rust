//! The ranking boards (`KLadder`). Goddess owns the data; this module keeps a copy.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use jx_role::{GoddessClient, LadderEntry, LADDER_COUNT};

use super::{Call, ServerModule};
use crate::listen::World;

/// Time between two reads of the ranking boards (`defMAX_STAT_QUERY_TIME`).
const INTERVAL: Duration = Duration::from_secs(5 * 3600);
const RETRY: Duration = Duration::from_secs(60);

/// The board with ID `n` is at `n - 1`.
#[derive(Default)]
pub(crate) struct LadderModule {
    boards: Arc<Mutex<Vec<Vec<LadderEntry>>>>,
}

impl LadderModule {
    #[cfg(test)]
    pub fn set(&self, boards: Vec<Vec<LadderEntry>>) {
        *self.boards.lock().expect("ladder") = boards;
    }
}

impl ServerModule for LadderModule {
    fn id(&self) -> &'static str {
        "ladder"
    }

    fn commands(&self) -> &'static [&'static str] {
        &["ladder"]
    }

    fn command(&self, _world: &World, call: &Call) -> String {
        let id = call.args.first().and_then(|id| id.parse().ok()).filter(|id| (1..=LADDER_COUNT).contains(id));
        let Some(id) = id else {
            return "fail ladder <id>\n".to_string();
        };
        format!("{}ok ladder\n", board_lines(&self.boards.lock().expect("ladder"), id))
    }

    /// Keeps the copy fresh, outside of the game loop. The old copy stays when Goddess does not answer.
    fn start(&self, goddess: Option<&Arc<GoddessClient>>) {
        let Some(goddess) = goddess else { return };
        let (goddess, boards) = (Arc::clone(goddess), Arc::clone(&self.boards));
        thread::spawn(move || loop {
            let wait = match goddess.get_ladder() {
                Ok(new) => {
                    *boards.lock().expect("ladder") = new;
                    INTERVAL
                }
                Err(err) => {
                    eprintln!("goddess ladder: {err}");
                    RETRY
                }
            };
            thread::sleep(wait);
        });
    }
}

/// Reply to a query of one ranking board (`KProtocolProcess::LadderQuery`). The name is last,
/// because it can hold any character.
fn board_lines(boards: &[Vec<LadderEntry>], id: usize) -> String {
    let board = id.checked_sub(1).and_then(|i| boards.get(i)).map_or(&[][..], Vec::as_slice);
    let lines: String = board.iter().map(|e| format!("ladder {id}|{}|{}\n", e.value, e.name)).collect();
    format!("{lines}ladder_end {id}\n")
}
