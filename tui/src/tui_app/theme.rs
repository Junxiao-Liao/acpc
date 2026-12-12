use ratatui::style::Color;

pub const ACCENT: Color = Color::Rgb(212, 134, 82);
pub const TEXT: Color = Color::Reset;
pub const TEXT_MUTED: Color = Color::Rgb(148, 146, 140);
pub const TEXT_FAINT: Color = Color::Rgb(102, 100, 96);
pub const USER_COLOR: Color = Color::Rgb(234, 198, 146);
pub const TOOL_COLOR: Color = Color::Rgb(126, 184, 180);
pub const CODE_COLOR: Color = Color::Rgb(168, 198, 232);
pub const WARN_COLOR: Color = Color::Rgb(232, 168, 88);
pub const OK_COLOR: Color = Color::Rgb(124, 194, 136);
pub const ERR_COLOR: Color = Color::Rgb(232, 114, 114);
pub const BORDER: Color = Color::Rgb(84, 84, 82);
pub const ROW_FOCUS_BG: Color = Color::Rgb(46, 48, 56);

pub const FOCUS_GUTTER: &str = "› ";
pub const EMPTY_GUTTER: &str = "  ";
pub const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
