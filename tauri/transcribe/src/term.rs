//! The terminal and every way a stop can be requested: Esc / Ctrl+C (read as keys in raw mode),
//! SIGINT, SIGTERM, SIGHUP, and the Windows console's close / shutdown events, all funnelled into
//! one channel.

use std::io::{IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crossterm::event::{self, KeyCode, KeyEventKind, KeyModifiers};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Esc,
    CtrlC,
    Yes,
    No,
    Enter,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Key(Key),
    /// SIGINT (Ctrl+C when keys are not read in raw mode), or Ctrl+Break on Windows.
    Interrupt,
    /// SIGTERM.
    Terminate,
    /// SIGHUP, or Windows closing the console / logging off / shutting down: nobody can answer.
    Hangup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Esc or Ctrl+C typed in the terminal.
    User,
    Interrupt,
    Terminate,
    Hangup,
}

impl Reason {
    /// The shell convention: 128 + signal number.
    pub fn exit_code(self) -> i32 {
        match self {
            Reason::User | Reason::Interrupt => 130,
            Reason::Terminate => 143,
            Reason::Hangup => 129,
        }
    }

    pub fn describe(self) -> &'static str {
        match self {
            Reason::User => "",
            Reason::Interrupt => "Received SIGINT. ",
            Reason::Terminate => "Received SIGTERM. ",
            Reason::Hangup => "The terminal closed. ",
        }
    }
}

impl Event {
    /// The stop this event asks for, if it asks for one.
    pub fn stop_reason(self) -> Option<Reason> {
        match self {
            Event::Key(Key::Esc | Key::CtrlC) => Some(Reason::User),
            Event::Key(_) => None,
            Event::Interrupt => Some(Reason::Interrupt),
            Event::Terminate => Some(Reason::Terminate),
            Event::Hangup => Some(Reason::Hangup),
        }
    }
}

/// Forward OS signals into the event channel. Registering them also stops the default
/// "terminate immediately", so the transcript can be saved.
#[cfg(unix)]
pub fn forward_signals(tx: &UnboundedSender<Event>) -> std::io::Result<()> {
    use tokio::signal::unix::{signal, SignalKind};
    for (kind, ev) in [
        (SignalKind::interrupt(), Event::Interrupt),
        (SignalKind::terminate(), Event::Terminate),
        (SignalKind::hangup(), Event::Hangup),
    ] {
        let mut stream = signal(kind)?;
        let tx = tx.clone();
        tokio::spawn(async move {
            while stream.recv().await.is_some() {
                if tx.send(ev).is_err() {
                    break;
                }
            }
        });
    }
    Ok(())
}

#[cfg(windows)]
pub fn forward_signals(tx: &UnboundedSender<Event>) -> std::io::Result<()> {
    use tokio::signal::windows;
    macro_rules! forward {
        ($make:expr, $ev:expr) => {{
            let mut stream = $make?;
            let tx = tx.clone();
            tokio::spawn(async move {
                while stream.recv().await.is_some() {
                    if tx.send($ev).is_err() {
                        break;
                    }
                }
            });
        }};
    }
    forward!(windows::ctrl_c(), Event::Interrupt);
    forward!(windows::ctrl_break(), Event::Interrupt);
    // Windows ends the process a few seconds after these, so there is no time to ask.
    forward!(windows::ctrl_close(), Event::Hangup);
    forward!(windows::ctrl_logoff(), Event::Hangup);
    forward!(windows::ctrl_shutdown(), Event::Hangup);
    Ok(())
}

pub struct Term {
    /// A person can answer: stdin and stderr are terminals and keys are being read.
    pub interactive: bool,
    stdout_tty: bool,
    stderr_tty: bool,
    raw: bool,
    status: Option<String>,
    stop_keys: Arc<AtomicBool>,
}

fn key_of(k: event::KeyEvent) -> Key {
    match k.code {
        KeyCode::Esc => Key::Esc,
        KeyCode::Char('c' | 'C') if k.modifiers.contains(KeyModifiers::CONTROL) => Key::CtrlC,
        KeyCode::Char('y' | 'Y') => Key::Yes,
        KeyCode::Char('n' | 'N') => Key::No,
        KeyCode::Enter => Key::Enter,
        _ => Key::Other,
    }
}

impl Term {
    /// Raw mode (so Esc and Ctrl+C arrive as keys) when a person is at the terminal.
    pub fn start(tx: UnboundedSender<Event>) -> Term {
        let stdout_tty = std::io::stdout().is_terminal();
        let stderr_tty = std::io::stderr().is_terminal();
        let stop_keys = Arc::new(AtomicBool::new(false));
        let raw = std::io::stdin().is_terminal() && stderr_tty && crossterm::terminal::enable_raw_mode().is_ok();
        if raw {
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                let _ = crossterm::terminal::disable_raw_mode();
                previous(info);
            }));
            let stop = stop_keys.clone();
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match event::poll(Duration::from_millis(100)) {
                        Ok(true) => {
                            if let Ok(event::Event::Key(k)) = event::read() {
                                // Windows reports releases too.
                                if k.kind == KeyEventKind::Press && tx.send(Event::Key(key_of(k))).is_err() {
                                    break;
                                }
                            }
                        }
                        Ok(false) => {}
                        Err(_) => break,
                    }
                }
            });
        }
        Term { interactive: raw, stdout_tty, stderr_tty, raw, status: None, stop_keys }
    }

    /// No terminal at all (tests).
    #[cfg(test)]
    pub fn detached() -> Term {
        Term {
            interactive: false,
            stdout_tty: false,
            stderr_tty: false,
            raw: false,
            status: None,
            stop_keys: Arc::new(AtomicBool::new(false)),
        }
    }

    fn nl(&self, tty: bool) -> &'static str {
        // Raw mode turns off the terminal's own \n → \r\n; files and pipes get plain \n.
        if self.raw && tty { "\r\n" } else { "\n" }
    }

    pub fn stdout_is_terminal(&self) -> bool {
        self.stdout_tty
    }

    fn clear_status(&self) {
        if self.status.is_some() && self.stderr_tty {
            eprint!("\r\x1b[2K");
        }
    }

    fn draw_status(&self) {
        if let (Some(text), true) = (&self.status, self.stderr_tty) {
            eprint!("\r\x1b[2K{text}");
            let _ = std::io::stderr().flush();
        }
    }

    /// One transcript line on stdout, under the status line.
    pub fn line(&mut self, text: &str) {
        self.clear_status();
        let mut out = std::io::stdout().lock();
        let _ = write!(out, "{text}{}", self.nl(self.stdout_tty));
        let _ = out.flush();
        drop(out);
        self.draw_status();
    }

    /// A message on stderr.
    pub fn note(&mut self, text: &str) {
        self.clear_status();
        eprint!("{text}{}", self.nl(self.stderr_tty));
        self.draw_status();
    }

    /// The live status line (only drawn on a terminal).
    pub fn set_status(&mut self, text: Option<String>) {
        self.clear_status();
        self.status = text;
        self.draw_status();
    }

    pub fn ask(&mut self, question: &str) {
        self.clear_status();
        eprint!("{question}");
        let _ = std::io::stderr().flush();
    }

    pub fn answer(&mut self, text: &str) {
        eprint!("{text}{}", self.nl(self.stderr_tty));
        self.draw_status();
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        self.clear_status();
        self.stop_keys.store(true, Ordering::Relaxed);
        if self.raw {
            let _ = crossterm::terminal::disable_raw_mode();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEvent;

    #[test]
    fn keys_and_reasons() {
        assert_eq!(key_of(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)), Key::CtrlC);
        assert_eq!(key_of(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE)), Key::Other);
        assert_eq!(key_of(KeyEvent::new(KeyCode::Char('Y'), KeyModifiers::SHIFT)), Key::Yes);
        assert_eq!(Event::Key(Key::Esc).stop_reason(), Some(Reason::User));
        assert_eq!(Event::Key(Key::Yes).stop_reason(), None);
        assert_eq!(Event::Terminate.stop_reason().map(Reason::exit_code), Some(143));
        assert_eq!(Event::Hangup.stop_reason().map(Reason::exit_code), Some(129));
    }
}
