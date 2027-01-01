use std::io::{self, BufWriter, Stdout};
use std::panic;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use acpc_core::diagnostics::{Operation, Timed, Timing};
use crossterm::cursor::Show;
use crossterm::event::{
    DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableFocusChange, EnableMouseCapture, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use crossterm::style::force_color_output;
use crossterm::terminal::{
    BeginSynchronizedUpdate, EndSynchronizedUpdate, EnterAlternateScreen, LeaveAlternateScreen,
    disable_raw_mode, enable_raw_mode,
};
use crossterm::{execute, queue};
use ratatui::Terminal;
use ratatui::backend::{Backend, CrosstermBackend};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};

pub(crate) type AppTerminal = Terminal<CrosstermBackend<BufWriter<Stdout>>>;

static COLORS_UNWANTED: LazyLock<bool> =
    LazyLock::new(|| std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty()));

static KEYBOARD_ENHANCED: AtomicBool = AtomicBool::new(false);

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
            EnableFocusChange
        )?;
        let guard = Self;
        let enhanced = execute!(
            io::stdout(),
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        );
        KEYBOARD_ENHANCED.store(enhanced.is_ok(), Ordering::Relaxed);
        Ok(guard)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

pub(crate) fn create_terminal() -> anyhow::Result<AppTerminal> {
    if *COLORS_UNWANTED {
        force_color_output(true);
    }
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
    let timing = Timing::start(Operation::DrawScreen);
    let _ = queue!(terminal.backend_mut(), BeginSynchronizedUpdate);
    if force_full_redraw {
        terminal.resize(Rect::from(size))?;
    }
    let draw_result = terminal
        .draw(|frame| {
            draw_frame(frame);
            if *COLORS_UNWANTED {
                keep_only_text_attributes(frame.buffer_mut());
            }
        })
        .map(|_| ());
    let _ = queue!(terminal.backend_mut(), EndSynchronizedUpdate);
    let flush_result = terminal.backend_mut().flush();
    let drawn = draw_result.and(flush_result);
    timing.end(Timed::ended(&drawn));
    drawn
}

fn keep_only_text_attributes(buffer: &mut Buffer) {
    for cell in &mut buffer.content {
        if cell.fg == Color::DarkGray {
            cell.modifier.insert(Modifier::DIM);
        }
        cell.fg = Color::Reset;
        cell.bg = Color::Reset;
    }
}

fn restore_terminal() {
    if KEYBOARD_ENHANCED.swap(false, Ordering::Relaxed) {
        let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
    }
    let _ = execute!(
        io::stdout(),
        EndSynchronizedUpdate,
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
