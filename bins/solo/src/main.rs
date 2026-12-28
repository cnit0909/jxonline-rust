use std::path::PathBuf;
use std::process::ExitCode;

/// `solo [folder of the pack] [data folder]`
fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let pack = args.next().map(PathBuf::from).unwrap_or_else(jx_data::original_pack_dir);
    let data = args.next().unwrap_or_else(|| "data".into());
    match solo::run(data.into(), pack) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("solo: {err}");
            ExitCode::from(1)
        }
    }
}
