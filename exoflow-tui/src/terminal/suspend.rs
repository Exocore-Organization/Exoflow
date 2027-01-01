//! Terminal modes are owned by the UI thread. Signal handlers only wake
//! the event loop so terminal I/O never runs in a Unix signal handler.
use std::io::{self, Write};

use crossterm::{
    cursor::{MoveTo, SetCursorStyle, Show},
    event, execute,
    style::{Attribute, ResetColor, SetAttribute},
    terminal::{
        self, Clear, ClearType, EndSynchronizedUpdate, EnterAlternateScreen, LeaveAlternateScreen,
    },
};

fn enable_modes(output: &mut impl Write, mouse: bool) -> io::Result<()> {
    execute!(
        output,
        EnterAlternateScreen,
        Clear(ClearType::All),
        MoveTo(0, 0),
        event::EnableBracketedPaste,
        event::EnableFocusChange,
        SetCursorStyle::BlinkingBar
    )?;
    if mouse {
        execute!(output, event::EnableMouseCapture)?;
    }
    Ok(())
}

pub(super) fn enter(output: &mut impl Write, mouse: bool) -> io::Result<()> {
    terminal::enable_raw_mode()?;
    if let Err(error) = enable_modes(output, mouse) {
        restore(output);
        return Err(error);
    }
    Ok(())
}

// End an interrupted synchronized draw before returning to the shell. Always
// attempt to restore the screen and line discipline even if a mode failed.
fn disable_modes(output: &mut impl Write) -> io::Result<()> {
    let modes = execute!(
        output,
        EndSynchronizedUpdate,
        event::DisableFocusChange,
        event::DisableBracketedPaste,
    );
    // Windows may reject this command if capture was never enabled.
    let mouse = execute!(output, event::DisableMouseCapture);
    let screen = execute!(
        output,
        SetAttribute(Attribute::Reset),
        ResetColor,
        SetCursorStyle::DefaultUserShape,
        LeaveAlternateScreen,
        Show
    );
    modes.and(mouse).and(screen)
}

fn leave(output: &mut impl Write) -> io::Result<()> {
    disable_modes(output).and(terminal::disable_raw_mode())
}

pub(super) fn restore(output: &mut impl Write) {
    // Used from Drop, including panic unwinding and cancelled UI futures.
    let _ = leave(output);
}

#[cfg(unix)]
pub(super) fn shortcut(key: event::KeyEvent) -> bool {
    key.kind == event::KeyEventKind::Press
        && key.modifiers == event::KeyModifiers::CONTROL
        && matches!(key.code, event::KeyCode::Char('z' | 'Z'))
}

#[cfg(unix)]
pub(super) fn pause(tui: &mut super::Tui, mouse: bool) -> io::Result<()> {
    use nix::{
        sys::signal::{Signal, raise},
        unistd::{getpgrp, tcgetpgrp},
    };

    leave(tui.terminal.backend_mut())?;
    // SIGTSTP is handled by Tokio. SIGSTOP suspends only this process and
    // returns here after SIGCONT. A shell's "bg" must not reclaim the tty.
    loop {
        raise(Signal::SIGSTOP)?;
        if !tcgetpgrp(io::stdin()).is_ok_and(|group| group != getpgrp()) {
            break;
        }
    }
    enter(tui.terminal.backend_mut(), mouse)?;
    // The shell may have changed both the size and the visible contents.
    // Invalidate Ratatui's back buffer even for a same-size resume.
    let size = tui.terminal.size()?;
    tui.terminal.resize(size.into())
}

pub(super) enum Action {
    #[cfg(unix)]
    Pause,
    Exit,
}

#[cfg(unix)]
pub(super) struct Signals {
    stop: tokio::signal::unix::Signal,
    terminate: tokio::signal::unix::Signal,
    hangup: tokio::signal::unix::Signal,
    interrupt: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl Signals {
    pub(super) fn new() -> io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};

        Ok(Self {
            stop: signal(SignalKind::from_raw(nix::libc::SIGTSTP))?,
            terminate: signal(SignalKind::terminate())?,
            hangup: signal(SignalKind::hangup())?,
            interrupt: signal(SignalKind::interrupt())?,
        })
    }

    pub(super) async fn recv(&mut self) -> Action {
        // Ctrl+C in raw mode remains a key event. Only an external SIGINT
        // follows this path, where normal cancellation and session saving run.
        tokio::select! {
            biased;
            _ = self.terminate.recv() => Action::Exit,
            _ = self.hangup.recv() => Action::Exit,
            _ = self.interrupt.recv() => Action::Exit,
            _ = self.stop.recv() => Action::Pause,
        }
    }
}

#[cfg(windows)]
pub(super) struct Signals(tokio::signal::windows::CtrlBreak);

#[cfg(windows)]
impl Signals {
    pub(super) fn new() -> io::Result<Self> {
        tokio::signal::windows::ctrl_break().map(Self)
    }

    pub(super) async fn recv(&mut self) -> Action {
        self.0.recv().await;
        Action::Exit
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn mode_updates_balance_sgr_and_leave_the_cursor_visible() {
        for capture in [true, false] {
            let mut bytes = Vec::new();
            enable_modes(&mut bytes, capture).unwrap();
            let begin = String::from_utf8(std::mem::take(&mut bytes)).unwrap();
            assert_eq!(begin.contains("\x1b[?1006h"), capture);
            disable_modes(&mut bytes).unwrap();
            let end = String::from_utf8(bytes).unwrap();
            for code in [1049, 1004, 2004] {
                assert!(begin.contains(&format!("\x1b[?{code}h")));
                assert!(end.contains(&format!("\x1b[?{code}l")));
            }
            assert!(end.starts_with("\x1b[?2026l"));
            assert!(end.contains("\x1b[?1006l"));
            assert!(end.ends_with("\x1b[?25h"));
        }
    }

    #[test]
    fn only_a_single_control_z_press_requests_suspension() {
        use event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
        let mut key = KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL);
        assert!(shortcut(key));
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            key.kind = kind;
            assert!(!shortcut(key));
        }
        assert!(!shortcut(KeyEvent::new(
            KeyCode::Char('z'),
            KeyModifiers::NONE
        )));
        assert!(!shortcut(KeyEvent::new(
            KeyCode::Char('c'),
            KeyModifiers::CONTROL
        )));
    }
}
