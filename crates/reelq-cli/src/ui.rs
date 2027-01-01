//! Terminal output: results on stdout, everything else on stderr.
use reelq_core::{Error, Result};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::io::{BufRead, IsTerminal, Write};
use std::time::{Duration, Instant};

pub struct Ui {
    pub json: bool,
    tty: bool,
    /// A progress line is on screen and must be cleared first.
    line: Cell<bool>,
    drawn: Cell<Option<Instant>>,
    /// Extra fields for the JSON error object, such as the job that failed.
    context: RefCell<Value>,
    /// The JSON object was printed already.
    done: Cell<bool>,
}

impl Ui {
    pub fn new(json: bool) -> Self {
        Ui {
            json,
            tty: std::io::stderr().is_terminal(),
            line: Cell::new(false),
            drawn: Cell::new(None),
            context: RefCell::new(json!({})),
            done: Cell::new(false),
        }
    }

    pub fn context(&self, key: &str, value: Value) {
        self.context.borrow_mut()[key] = value;
    }

    fn clear(&self) {
        if self.line.replace(false) {
            eprint!("\r\x1b[K");
        }
    }

    pub fn note(&self, text: &str) {
        self.clear();
        eprintln!("{text}");
    }

    /// Replaceable status line; shown on terminals only.
    pub fn progress(&self, text: &str) {
        let recent = |t: Instant| t.elapsed() < Duration::from_millis(100);
        if !self.tty || self.drawn.get().is_some_and(recent) {
            return;
        }
        self.drawn.set(Some(Instant::now()));
        self.line.set(true);
        eprint!("\r\x1b[K{text}");
        let _ = std::io::stderr().flush();
    }

    /// Print the result: `value` with --json, otherwise `text`.
    pub fn result(&self, mut value: Value, text: &str) {
        self.clear();
        if self.json {
            if value.get("ok").is_none() {
                value["ok"] = json!(true);
            }
            self.done.set(true);
            println!("{value:#}");
        } else if !text.is_empty() {
            println!("{text}");
        }
    }

    pub fn error(&self, e: &Error) {
        self.clear();
        if self.json && !self.done.get() {
            let mut v = self.context.borrow().clone();
            v["ok"] = json!(false);
            v["error"] = json!({ "code": e.code(), "message": e.to_string() });
            println!("{v:#}");
        } else {
            eprintln!("error: {e}");
        }
    }

    /// Ask on a terminal. `Ok(false)` means nobody can answer.
    pub fn confirm(&self, question: &str) -> Result<bool> {
        if self.json || !self.tty || !std::io::stdin().is_terminal() {
            return Ok(false);
        }
        self.clear();
        eprint!("{question} [y/N] ");
        std::io::stderr().flush()?;
        let mut answer = String::new();
        std::io::stdin().lock().read_line(&mut answer)?;
        if matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            Ok(true)
        } else {
            Err(Error::NeedsConfirmation(
                "cancelled; nothing was sent".into(),
            ))
        }
    }
}

pub fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1e6)
}
