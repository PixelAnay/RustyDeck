//! `rd-ai-provider claude-code|codex`: process provider for the first-party AI plugins.
//! `rd-ai-provider hook claude-code [--port N] [--token-file F]`: the permission hook (reads stdin, prints JSON).

use std::io::{Read, Write};
use std::process::ExitCode;

use rd_plugins::ai::{claude::Claude, codex::Codex, hookcli, serve, AiProvider};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("hook") if args.get(1).map(String::as_str) == Some("claude-code") => {
            let mut input = String::new();
            let _ = std::io::stdin().read_to_string(&mut input);
            let a = hookcli::parse_args(&args[2..]);
            if let Some(out) = hookcli::run_claude(&a, &input, hookcli::WAIT) {
                let _ = writeln!(std::io::stdout(), "{out}");
            }
            ExitCode::SUCCESS
        }
        Some(kind @ ("claude-code" | "codex")) => {
            let mut provider: Box<dyn AiProvider> = if kind == "codex" {
                Box::new(Codex::default())
            } else {
                Box::new(Claude::default())
            };
            let stdin = std::io::BufReader::new(std::io::stdin());
            match serve(stdin, std::io::stdout(), provider.as_mut()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::from(1),
            }
        }
        _ => {
            eprintln!("usage: rd-ai-provider claude-code | codex | hook claude-code [--port N] [--token-file F]");
            ExitCode::from(2)
        }
    }
}
