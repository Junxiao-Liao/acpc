use std::io::{self, BufWriter, Stdout};
use std::panic;

use crossterm::cursor::Show;
use crossterm::event::{
    DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableFocusChange, EnableMouseCapture, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use crossterm::terminal::{
    BeginSynchronizedUpdate, EndSynchronizedUpdate, EnterAlternateScreen, LeaveAlternateScreen,
    disable_raw_mode, enable_raw_mode,
};
use crossterm::{execute, queue};
use ratatui::Terminal;
use ratatui::backend::{Backend, CrosstermBackend};
use ratatui::layout::Rect;

pub(crate) type AppTerminal = Terminal<CrosstermBackend<BufWriter<Stdout>>>;

pub(crate) struct TerminalGuard;

impl TerminalGuard {
    pub(crate) fn enter() -> anyhow::Result<Self> {
        install_panic_hook();
        enable_raw_mode()?;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableBracketedPaste,
            EnableMouseCapture,
            EnableFocusChange,
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        )?;
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

pub(crate) fn create_terminal() -> anyhow::Result<AppTerminal> {
    let writer = BufWriter::with_capacity(64 * 1024, io::stdout());
    let backend = CrosstermBackend::new(writer);
    let mut terminal = Terminal::new(backend)?;
    let size = terminal.size()?;
    if size.width > 0 && size.height > 0 {
        terminal.resize(Rect::from(size))?;
    }
    Ok(terminal)
}

pub(crate) fn draw_synchronized(
    terminal: &mut AppTerminal,
    force_full_redraw: bool,
    draw_frame: impl FnOnce(&mut ratatui::Frame<'_>),
) -> io::Result<()> {
    let size = terminal.size()?;
    if size.width == 0 || size.height == 0 {
        return Ok(());
    }
    let _ = queue!(terminal.backend_mut(), BeginSynchronizedUpdate);
    if force_full_redraw {
        terminal.resize(Rect::from(size))?;
    }
    let draw_result = terminal.draw(draw_frame).map(|_| ());
    let _ = queue!(terminal.backend_mut(), EndSynchronizedUpdate);
    let flush_result = terminal.backend_mut().flush();
    draw_result?;
    flush_result
}

fn restore_terminal() {
    let _ = execute!(
        io::stdout(),
        EndSynchronizedUpdate,
        PopKeyboardEnhancementFlags,
        DisableFocusChange,
        DisableMouseCapture,
        DisableBracketedPaste,
        Show,
        LeaveAlternateScreen
    );
    let _ = disable_raw_mode();
}

fn install_panic_hook() {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            restore_terminal();
            previous(info);
        }));
    });
}
