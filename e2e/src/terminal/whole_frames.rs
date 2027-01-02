use std::num::NonZero;

const FRAME_BEGINS: u64 = u64::from_be_bytes(*b"\x1b[?2026h");
const FRAME_ENDS: u64 = u64::from_be_bytes(*b"\x1b[?2026l");

pub(crate) struct WholeFrameScreen {
    terminal: vt100::Parser,
    frame_before: Option<String>,
    last_eight_bytes: u64,
}

impl WholeFrameScreen {
    pub(crate) fn new(rows: u16, columns: u16) -> Self {
        Self {
            terminal: vt100::Parser::new(nonzero(rows), nonzero(columns), 2000),
            frame_before: None,
            last_eight_bytes: 0,
        }
    }

    pub(crate) fn resize(&mut self, rows: u16, columns: u16) {
        self.terminal.set_size(nonzero(rows), nonzero(columns));
    }

    pub(crate) fn size(&self) -> (NonZero<u16>, NonZero<u16>) {
        self.terminal.screen().size()
    }

    pub(crate) fn process(&mut self, bytes: &[u8]) {
        let mut processed = 0;
        for (index, &byte) in bytes.iter().enumerate() {
            self.last_eight_bytes = (self.last_eight_bytes << 8) | u64::from(byte);
            if cfg!(windows) || ![FRAME_BEGINS, FRAME_ENDS].contains(&self.last_eight_bytes) {
                continue;
            }
            self.terminal.process(&bytes[processed..=index]);
            processed = index + 1;
            self.frame_before = (self.last_eight_bytes == FRAME_BEGINS).then(|| self.text());
        }
        self.terminal.process(&bytes[processed..]);
    }

    pub(crate) fn end_unfinished_frame(&mut self) {
        self.frame_before = None;
    }

    pub(crate) fn text(&self) -> String {
        self.frame_before
            .clone()
            .unwrap_or_else(|| drawn_text(self.terminal.screen()))
    }

    pub(crate) fn cursor_position(&self) -> (u16, u16) {
        self.terminal.screen().cursor_position()
    }
}

fn drawn_text(screen: &vt100::Screen) -> String {
    if !screen.alternate_screen() {
        return screen.contents();
    }
    let (_, columns) = screen.size();
    let rows: Vec<String> = screen.rows(0, columns.get()).collect();
    rows.join("\n").trim_end_matches('\n').to_owned()
}

fn nonzero(value: u16) -> NonZero<u16> {
    NonZero::new(value.max(1)).unwrap_or(NonZero::<u16>::MIN)
}
