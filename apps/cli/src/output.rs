use std::{
    borrow::Cow,
    io::{self, IsTerminal, Write},
};

#[derive(Clone, Copy)]
pub(super) enum Signal {
    #[cfg(any(feature = "ai-config", feature = "migrations"))]
    Brand,
    #[cfg(feature = "migrations")]
    Accent,
    Info,
    Success,
    Error,
}

pub(super) fn human_status(signal: Signal, message: &str) {
    let (marker, color) = match signal {
        #[cfg(any(feature = "ai-config", feature = "migrations"))]
        Signal::Brand => ("*", "35"),
        #[cfg(feature = "migrations")]
        Signal::Accent => (">", "92"),
        Signal::Info => ("i", "36"),
        Signal::Success => ("+", "32"),
        Signal::Error => ("x", "31"),
    };
    let message = terminal_safe(message);
    let result = if color_enabled(false) {
        stdout_line(&format!("\x1b[{color}m{marker}\x1b[0m {message}"))
    } else {
        stdout_line(&format!("{marker} {message}"))
    };
    if let Err(error) = result {
        human_error(&error);
    }
}

pub(super) fn human_error(message: &str) {
    let message = terminal_safe(message);
    if color_enabled(true) {
        let _ = writeln!(io::stderr().lock(), "\x1b[31merror:\x1b[0m {message}");
    } else {
        let _ = writeln!(io::stderr().lock(), "error: {message}");
    }
}

pub(super) fn human_line(message: &str) {
    if let Err(error) = stdout_line(&terminal_safe(message)) {
        human_error(&error);
    }
}

pub(super) fn stdout_line(message: &str) -> Result<(), String> {
    stdout_write(message, true)
}

pub(super) fn stdout_text(message: &str) -> Result<(), String> {
    stdout_write(message, false)
}

fn stdout_write(message: &str, newline: bool) -> Result<(), String> {
    let mut stdout = io::stdout().lock();
    let result = stdout_write_to(&mut stdout, message, newline);
    result.map_err(|error| format!("failed to write CLI output: {error}"))
}

pub(super) fn stdout_write_to(
    writer: &mut impl Write,
    message: &str,
    newline: bool,
) -> io::Result<()> {
    let result = writer
        .write_all(message.as_bytes())
        .and_then(|()| {
            if newline {
                writer.write_all(b"\n")
            } else {
                Ok(())
            }
        })
        .and_then(|()| writer.flush());
    match result {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        other => other,
    }
}

pub(super) fn color_enabled(stderr: bool) -> bool {
    let is_terminal = if stderr {
        std::io::stderr().is_terminal()
    } else {
        std::io::stdout().is_terminal()
    };
    let no_color = std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());
    let dumb_terminal = std::env::var_os("TERM").is_some_and(|value| value == "dumb");
    is_terminal && !no_color && !dumb_terminal
}

pub(super) fn terminal_safe(message: &str) -> Cow<'_, str> {
    if message.chars().any(char::is_control) {
        Cow::Owned(message.chars().flat_map(char::escape_default).collect())
    } else {
        Cow::Borrowed(message)
    }
}
