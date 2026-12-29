mod arguments;
mod card;
mod changes;
pub(crate) mod detail;
mod detail_lines;
mod fields;
mod heading;
pub(crate) mod images;

pub(crate) use card::{
    ToolDisplay, failed as tool_failed, tool_heading, tool_lines, tool_title_row,
};
