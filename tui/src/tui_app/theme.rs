use std::sync::atomic::{AtomicUsize, Ordering};

use ratatui::style::{Color, Modifier};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ThemeId {
    #[default]
    Auto,
    Light,
    Dark,
    Color16,
    HighContrast,
}

impl ThemeId {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Color16 => "16-color",
            Self::HighContrast => "high-contrast",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            "16" | "16-color" | "color16" => Some(Self::Color16),
            "high" | "high-contrast" | "high_contrast" | "contrast" => Some(Self::HighContrast),
            _ => None,
        }
    }

    pub(crate) fn names() -> &'static str {
        "auto, light, dark, 16-color, high-contrast"
    }
}

#[derive(Clone, Copy)]
struct Palette {
    canvas_bg: Color,
    surface_bg: Color,
    row_focus_bg: Color,
    text: Color,
    text_strong: Color,
    title: Color,
    text_muted: Color,
    text_faint: Color,
    rule: Color,
    accent: Color,
    warn: Color,
    error: Color,
    ok: Color,
    user: Color,
    tool: Color,
    code: Color,
    scroll_track: Color,
    scroll_thumb: Color,
}

const AUTO: Palette = Palette {
    canvas_bg: Color::Reset,
    surface_bg: Color::Reset,
    row_focus_bg: Color::Reset,
    text: Color::Reset,
    text_strong: Color::Reset,
    title: Color::Cyan,
    text_muted: Color::DarkGray,
    text_faint: Color::DarkGray,
    rule: Color::DarkGray,
    accent: Color::Green,
    warn: Color::Yellow,
    error: Color::Red,
    ok: Color::Green,
    user: Color::Yellow,
    tool: Color::Cyan,
    code: Color::Cyan,
    scroll_track: Color::DarkGray,
    scroll_thumb: Color::Gray,
};

const LIGHT: Palette = Palette {
    canvas_bg: Color::Rgb(248, 246, 239),
    surface_bg: Color::Rgb(239, 233, 216),
    row_focus_bg: Color::Rgb(232, 223, 200),
    text: Color::Rgb(29, 48, 43),
    text_strong: Color::Rgb(15, 31, 27),
    title: Color::Rgb(15, 95, 120),
    text_muted: Color::Rgb(89, 104, 98),
    text_faint: Color::Rgb(124, 136, 129),
    rule: Color::Rgb(206, 200, 187),
    accent: Color::Rgb(17, 84, 70),
    warn: Color::Rgb(165, 83, 54),
    error: Color::Rgb(168, 48, 40),
    ok: Color::Rgb(17, 84, 70),
    user: Color::Rgb(128, 82, 38),
    tool: Color::Rgb(17, 84, 70),
    code: Color::Rgb(43, 91, 127),
    scroll_track: Color::Rgb(206, 200, 187),
    scroll_thumb: Color::Rgb(139, 145, 137),
};

const DARK: Palette = Palette {
    canvas_bg: Color::Rgb(20, 27, 25),
    surface_bg: Color::Rgb(28, 38, 35),
    row_focus_bg: Color::Rgb(37, 54, 49),
    text: Color::Rgb(238, 235, 226),
    text_strong: Color::Rgb(248, 246, 239),
    title: Color::Rgb(123, 198, 194),
    text_muted: Color::Rgb(154, 169, 162),
    text_faint: Color::Rgb(105, 122, 114),
    rule: Color::Rgb(56, 72, 66),
    accent: Color::Rgb(92, 189, 160),
    warn: Color::Rgb(224, 146, 112),
    error: Color::Rgb(235, 115, 107),
    ok: Color::Rgb(92, 189, 160),
    user: Color::Rgb(224, 178, 112),
    tool: Color::Rgb(92, 189, 160),
    code: Color::Rgb(126, 180, 216),
    scroll_track: Color::Rgb(56, 72, 66),
    scroll_thumb: Color::Rgb(105, 122, 114),
};

const COLOR16: Palette = Palette {
    canvas_bg: Color::Reset,
    surface_bg: Color::Reset,
    row_focus_bg: Color::Reset,
    text: Color::Reset,
    text_strong: Color::Reset,
    title: Color::Cyan,
    text_muted: Color::DarkGray,
    text_faint: Color::DarkGray,
    rule: Color::DarkGray,
    accent: Color::Green,
    warn: Color::Yellow,
    error: Color::Red,
    ok: Color::Green,
    user: Color::Yellow,
    tool: Color::Cyan,
    code: Color::Cyan,
    scroll_track: Color::DarkGray,
    scroll_thumb: Color::Gray,
};

const HIGH_CONTRAST: Palette = Palette {
    canvas_bg: Color::Reset,
    surface_bg: Color::Reset,
    row_focus_bg: Color::Reset,
    text: Color::Reset,
    text_strong: Color::Reset,
    title: Color::Cyan,
    text_muted: Color::Reset,
    text_faint: Color::Reset,
    rule: Color::Reset,
    accent: Color::Cyan,
    warn: Color::Yellow,
    error: Color::Red,
    ok: Color::Green,
    user: Color::Yellow,
    tool: Color::Cyan,
    code: Color::Cyan,
    scroll_track: Color::DarkGray,
    scroll_thumb: Color::Reset,
};

static ACTIVE_THEME: AtomicUsize = AtomicUsize::new(0);

pub(super) fn active_theme() -> ThemeId {
    match ACTIVE_THEME.load(Ordering::Relaxed) {
        1 => ThemeId::Light,
        2 => ThemeId::Dark,
        3 => ThemeId::Color16,
        4 => ThemeId::HighContrast,
        _ => ThemeId::Auto,
    }
}

pub(super) fn set_active_theme(theme: ThemeId) {
    let value = match theme {
        ThemeId::Auto => 0,
        ThemeId::Light => 1,
        ThemeId::Dark => 2,
        ThemeId::Color16 => 3,
        ThemeId::HighContrast => 4,
    };
    ACTIVE_THEME.store(value, Ordering::Relaxed);
}

fn palette() -> Palette {
    match active_theme() {
        ThemeId::Auto => AUTO,
        ThemeId::Light => LIGHT,
        ThemeId::Dark => DARK,
        ThemeId::Color16 => COLOR16,
        ThemeId::HighContrast => HIGH_CONTRAST,
    }
}

pub(super) fn canvas_bg() -> Color {
    palette().canvas_bg
}

pub(super) fn surface_bg() -> Color {
    palette().surface_bg
}

pub(super) fn row_focus_bg() -> Color {
    palette().row_focus_bg
}

pub(super) fn text_color() -> Color {
    palette().text
}

pub(super) fn text_strong_color() -> Color {
    palette().text_strong
}

fn title_color() -> Color {
    palette().title
}

pub(super) fn text_muted_color() -> Color {
    palette().text_muted
}

pub(super) fn text_faint_color() -> Color {
    palette().text_faint
}

pub(super) fn border_color() -> Color {
    palette().rule
}

pub(super) fn border_focus_color() -> Color {
    palette().accent
}

pub(super) fn accent_color() -> Color {
    palette().accent
}

pub(super) fn warn_color() -> Color {
    palette().warn
}

pub(super) fn err_color() -> Color {
    palette().error
}

pub(super) fn ok_color() -> Color {
    palette().ok
}

pub(super) fn user_color() -> Color {
    palette().user
}

pub(super) fn tool_color() -> Color {
    palette().tool
}

pub(super) fn code_color() -> Color {
    palette().code
}

pub(super) fn hover_style() -> ratatui::style::Style {
    let plain = ratatui::style::Style::default();
    match active_theme() {
        ThemeId::Light => plain.bg(Color::Rgb(226, 216, 190)),
        ThemeId::Dark => plain.bg(Color::Rgb(33, 45, 41)),
        ThemeId::Auto | ThemeId::Color16 => plain.add_modifier(Modifier::UNDERLINED),
        ThemeId::HighContrast => plain.add_modifier(Modifier::REVERSED),
    }
}

pub(super) fn scroll_track_color() -> Color {
    palette().scroll_track
}

pub(super) fn scroll_thumb_color() -> Color {
    palette().scroll_thumb
}

pub(super) fn enforce_token_modifiers(mut style: ratatui::style::Style) -> ratatui::style::Style {
    if active_theme() == ThemeId::HighContrast {
        if (style.fg == Some(text_muted_color()) || style.fg == Some(text_faint_color()))
            && !style.add_modifier.contains(Modifier::BOLD)
        {
            style = style.add_modifier(Modifier::DIM);
        }
        style = enforce_status_modifiers(style);
    }
    style
}

pub(super) fn enforce_status_modifiers(mut style: ratatui::style::Style) -> ratatui::style::Style {
    if active_theme() == ThemeId::HighContrast
        && matches!(
            style.fg,
            Some(color)
                if color == accent_color() || color == warn_color() || color == err_color() || color == ok_color()
        )
    {
        style = style.add_modifier(Modifier::BOLD);
    }
    style
}

pub(super) fn filled_style(color: Color) -> ratatui::style::Style {
    ratatui::style::Style::default()
        .fg(color)
        .bg(canvas_bg())
        .add_modifier(Modifier::BOLD | Modifier::REVERSED)
}

pub(super) fn text_strong_style() -> ratatui::style::Style {
    ratatui::style::Style::default()
        .fg(text_strong_color())
        .add_modifier(Modifier::BOLD)
}

pub(super) fn title_style() -> ratatui::style::Style {
    ratatui::style::Style::default()
        .fg(title_color())
        .add_modifier(Modifier::BOLD)
}

pub(super) fn text_muted_style() -> ratatui::style::Style {
    let style = ratatui::style::Style::default().fg(text_muted_color());
    if active_theme() == ThemeId::HighContrast {
        style.add_modifier(Modifier::DIM)
    } else {
        style
    }
}

pub(super) fn notice_style() -> ratatui::style::Style {
    text_muted_style().add_modifier(Modifier::ITALIC)
}

pub(super) fn accent_style() -> ratatui::style::Style {
    high_contrast_bold(ratatui::style::Style::default().fg(accent_color()))
}

pub(super) fn warn_style() -> ratatui::style::Style {
    ratatui::style::Style::default()
        .fg(warn_color())
        .add_modifier(Modifier::BOLD)
}

pub(super) fn err_style() -> ratatui::style::Style {
    ratatui::style::Style::default()
        .fg(err_color())
        .add_modifier(Modifier::BOLD)
}

pub(super) fn ok_style() -> ratatui::style::Style {
    ratatui::style::Style::default()
        .fg(ok_color())
        .add_modifier(Modifier::BOLD)
}

fn high_contrast_bold(style: ratatui::style::Style) -> ratatui::style::Style {
    if active_theme() == ThemeId::HighContrast {
        style.add_modifier(Modifier::BOLD)
    } else {
        style
    }
}

pub(super) fn focus_modifier() -> Modifier {
    match active_theme() {
        ThemeId::HighContrast => Modifier::REVERSED,
        _ => Modifier::empty(),
    }
}

pub(super) const FOCUS_GUTTER: &str = "▸ ";
pub(super) const EMPTY_GUTTER: &str = "  ";
pub(super) const CRUMB_SEP: &str = " › ";
pub(super) const HAIRLINE: &str = "─";
pub(super) const SCROLL_TRACK: &str = "│";
pub(super) const SCROLL_THUMB: &str = "┃";
pub(super) const DIVIDER_IDLE: &str = "│";
pub(super) const DIVIDER_ACTIVE: &str = "┃";
pub(super) const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub(super) fn spinner_frame(tick: u64) -> &'static str {
    SPINNER
        .get(tick as usize % SPINNER.len())
        .copied()
        .unwrap_or_default()
}
