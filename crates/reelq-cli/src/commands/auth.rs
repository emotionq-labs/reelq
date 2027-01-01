//! The API key. It is read without echo and never printed.
use crate::ui::Ui;
use clap::Subcommand;
use reelq_core::client::Client;
use reelq_core::{config, Error, Result};
use serde_json::json;
use std::io::{BufRead, IsTerminal};

#[derive(Subcommand, Debug)]
pub enum Auth {
    /// Save an API key (typed without echo, or piped in). Get one at https://console.ltx.io/.
    Set,
    /// Show where the key comes from.
    Status {
        /// Also ask LTX whether it is valid (free).
        #[arg(long)]
        check: bool,
    },
    /// Remove the saved key.
    Clear,
}

impl Auth {
    pub fn run(self, ui: &Ui) -> Result<()> {
        match self {
            Auth::Set => {
                let key = if std::io::stdin().is_terminal() {
                    rpassword::prompt_password("LTX API key (not shown): ")?
                } else {
                    let mut line = String::new();
                    std::io::stdin().lock().read_line(&mut line)?;
                    line
                };
                let path = config::save_key(&key)?;
                ui.result(
                    json!({ "saved": path }),
                    &format!(
                        "saved to {}; test it with `reelq auth status --check`",
                        path.display()
                    ),
                );
            }
            Auth::Status { check } => {
                let (_, source) = config::api_key()?.ok_or_else(|| {
                    Error::Auth("no API key; run `reelq auth set` or set LTX_API_KEY".into())
                })?;
                if check {
                    // Listing translation projects is the only free request that needs a key.
                    Client::from_config()?.get("/v2/video-translation/projects")?;
                }
                let state = if check {
                    "valid key"
                } else {
                    "key found (not checked)"
                };
                ui.result(
                    json!({ "source": source, "checked": check }),
                    &format!("{state}: {source}"),
                );
            }
            Auth::Clear => {
                let removed = config::clear_key()?;
                let text = if removed {
                    "removed the saved key"
                } else {
                    "no saved key"
                };
                ui.result(json!({ "removed": removed }), text);
            }
        }
        Ok(())
    }
}
