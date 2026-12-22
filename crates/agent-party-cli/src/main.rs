//! Binary entry point for `ap` (Agent Party CLI).

use agent_party_cli::{execute, Cli};
use clap::Parser;

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let json_mode = cli.json;

    if let Err(err) = execute(cli).await {
        if json_mode {
            let payload = serde_json::json!({ "ok": false, "error": err });
            eprintln!(
                "{}",
                serde_json::to_string_pretty(&payload).unwrap_or_else(|_| err.clone())
            );
        } else {
            eprintln!("error: {err}");
        }
        std::process::exit(1);
    }
}
