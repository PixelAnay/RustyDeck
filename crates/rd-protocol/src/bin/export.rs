//! `cargo run -p rd-protocol --bin export` writes the generated files; `-- --check` only compares.

use rd_protocol::export::{json_schema, typescript, SCHEMA_PATH, TS_PATH};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn main() -> ExitCode {
    let check = std::env::args().any(|a| a == "--check");
    let mut stale = false;
    for (rel, content) in [(TS_PATH, typescript()), (SCHEMA_PATH, json_schema())] {
        let path = root().join(rel);
        if check {
            if std::fs::read_to_string(&path).ok().as_deref() != Some(content.as_str()) {
                eprintln!("stale: {rel}");
                stale = true;
            }
            continue;
        }
        if let Some(dir) = path.parent() {
            if let Err(e) = std::fs::create_dir_all(dir) {
                eprintln!("cannot create {}: {e}", dir.display());
                return ExitCode::FAILURE;
            }
        }
        if let Err(e) = std::fs::write(&path, content) {
            eprintln!("cannot write {rel}: {e}");
            return ExitCode::FAILURE;
        }
        println!("wrote {rel}");
    }
    if stale {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
