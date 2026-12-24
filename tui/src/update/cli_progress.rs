use std::collections::VecDeque;
use std::env;
use std::future::Future;
use std::io::{self, IsTerminal, Write};
use std::sync::Once;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::cli::terminal_output::write_stderr_line;

use crossterm::cursor::MoveToColumn;
use crossterm::queue;
use crossterm::terminal::{Clear, ClearType};
use unicode_width::UnicodeWidthStr;

const REDRAW_INTERVAL: Duration = Duration::from_millis(50);
const RATE_WINDOW: Duration = Duration::from_secs(3);
const FALLBACK_WIDTH: usize = 80;
const MIN_BAR_WIDTH: usize = 8;
const MAX_BAR_WIDTH: usize = 24;
const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
static ACTIVE_BARS: AtomicUsize = AtomicUsize::new(0);
static INTERRUPT_CLEANUP_ONCE: Once = Once::new();

pub(crate) struct CliStatusBar {
    interactive: bool,
    stage_index: usize,
    stage_total: usize,
    label: String,
    started: Instant,
    last_render: Option<Instant>,
    active_line: bool,
    spinner_index: usize,
    rate_samples: VecDeque<(Instant, u64)>,
    items_started: bool,
}

impl CliStatusBar {
    pub(crate) fn start(stage_index: usize, stage_total: usize, label: String) -> Self {
        let interactive = io::stderr().is_terminal() && env::var_os("NO_COLOR").is_none();
        let mut bar = Self {
            interactive,
            stage_index,
            stage_total,
            label,
            started: Instant::now(),
            last_render: None,
            active_line: false,
            spinner_index: 0,
            rate_samples: VecDeque::new(),
            items_started: false,
        };
        if interactive {
            install_interrupt_cleanup();
            let now = Instant::now();
            let line = bar.spinner_line(now, None);
            bar.draw(&line, now);
        } else {
            write_stderr_line(format_args!(
                "[{}/{}] {}",
                bar.stage_index, bar.stage_total, bar.label
            ));
        }
        bar
    }

    pub(crate) async fn wait_with_spinner<T, E, F>(&mut self, future: F) -> Result<T, E>
    where
        F: Future<Output = Result<T, E>>,
    {
        if !self.interactive {
            return future.await;
        }
        tokio::pin!(future);
        let mut interval = tokio::time::interval(REDRAW_INTERVAL);
        loop {
            tokio::select! {
                output = &mut future => return output,
                _ = interval.tick() => self.tick_spinner(),
            }
        }
    }

    pub(crate) fn tick_spinner(&mut self) {
        if !self.interactive {
            return;
        }
        let now = Instant::now();
        if !self.should_render(now, false) {
            return;
        }
        self.spinner_index = (self.spinner_index + 1) % SPINNER.len();
        let line = self.spinner_line(now, None);
        self.draw(&line, now);
    }

    pub(crate) fn set_bytes(&mut self, downloaded: u64, total: Option<u64>) {
        if !self.interactive {
            return;
        }
        let now = Instant::now();
        let first_update = self.rate_samples.is_empty();
        self.note_rate_sample(now, downloaded);
        let complete = total.is_some_and(|total| downloaded >= total);
        if !first_update && !self.should_render(now, complete) {
            return;
        }
        if total.is_none() {
            self.spinner_index = (self.spinner_index + 1) % SPINNER.len();
        }
        let line = self.byte_line(now, downloaded, total);
        self.draw(&line, now);
    }

    pub(crate) fn set_items(&mut self, completed: u64, total: u64, detail: &str) {
        if !self.interactive {
            return;
        }
        let now = Instant::now();
        let first_update = !self.items_started;
        self.items_started = true;
        if !first_update && !self.should_render(now, completed >= total) {
            return;
        }
        let line = self.item_line(completed, total, detail);
        self.draw(&line, now);
    }

    pub(crate) fn finish_ok(mut self, done_label: &str) {
        if self.interactive {
            let line = self.done_line(done_label);
            self.write_final_line(&line);
        }
        self.active_line = false;
    }

    pub(crate) fn finish_err(mut self) {
        if self.interactive && self.active_line {
            self.clear_line();
        }
        self.active_line = false;
    }

    fn note_rate_sample(&mut self, now: Instant, downloaded: u64) {
        if self.rate_samples.is_empty() {
            self.rate_samples.push_back((self.started, 0));
        }
        let update_latest = self.rate_samples.back().is_some_and(|(at, bytes)| {
            *bytes != downloaded && now.duration_since(*at) < REDRAW_INTERVAL
        });
        let append = self
            .rate_samples
            .back()
            .is_some_and(|(_, bytes)| *bytes != downloaded);
        if update_latest {
            if let Some((at, bytes)) = self.rate_samples.back_mut() {
                *at = now;
                *bytes = downloaded;
            }
        } else if append {
            self.rate_samples.push_back((now, downloaded));
        }
        while self.rate_samples.len() > 2
            && self
                .rate_samples
                .front()
                .is_some_and(|(at, _)| now.duration_since(*at) > RATE_WINDOW)
        {
            self.rate_samples.pop_front();
        }
    }

    fn rate_bytes_per_second(&self, downloaded: u64, now: Instant) -> f64 {
        let mut rate = 0.0;
        if let (Some((first_at, first_bytes)), Some((last_at, last_bytes))) =
            (self.rate_samples.front(), self.rate_samples.back())
        {
            let elapsed = last_at.duration_since(*first_at).as_secs_f64();
            if elapsed > 0.05 {
                rate = last_bytes.saturating_sub(*first_bytes) as f64 / elapsed;
            }
        }
        if rate <= 0.0 {
            let elapsed = now.duration_since(self.started).as_secs_f64();
            if elapsed > 0.0 {
                rate = downloaded as f64 / elapsed;
            }
        }
        rate.max(0.0)
    }

    fn should_render(&self, now: Instant, force: bool) -> bool {
        force
            || self
                .last_render
                .is_none_or(|last| now.duration_since(last) >= REDRAW_INTERVAL)
    }

    fn stage_prefix(&self) -> String {
        format!("[{}/{}]", self.stage_index, self.stage_total)
    }

    fn label_prefix(&self) -> String {
        format!("{} {}", self.stage_prefix(), self.label)
    }

    fn spinner_line(&self, now: Instant, detail: Option<String>) -> String {
        let spinner = SPINNER.get(self.spinner_index).copied().unwrap_or(' ');
        let base = format!("{} {} {}", self.stage_prefix(), spinner, self.label);
        let elapsed = format!("{:.1}s", now.duration_since(self.started).as_secs_f64());
        let candidates = match detail {
            Some(detail) if !detail.is_empty() => vec![
                format!("{base} {detail} {elapsed}"),
                format!("{base} {detail}"),
                format!("{base} {elapsed}"),
                base,
            ],
            _ => vec![format!("{base} {elapsed}"), base],
        };
        first_fitting_line(&candidates)
    }

    fn byte_line(&self, now: Instant, downloaded: u64, total: Option<u64>) -> String {
        let rate = self.rate_bytes_per_second(downloaded, now);
        let rate_text = format!("{}/s", format_bytes(rate as u64));
        let downloaded_text = format_bytes(downloaded);
        match total {
            Some(total) => {
                let total_text = format_bytes(total);
                let fraction = if total == 0 {
                    1.0
                } else {
                    (downloaded as f64 / total as f64).clamp(0.0, 1.0)
                };
                let percent = format!("{:.0}%", fraction * 100.0);
                let prefix = self.label_prefix();
                let details = [
                    format!("{percent}  {downloaded_text} / {total_text}  ({rate_text})"),
                    format!("{percent}  {downloaded_text} / {total_text}"),
                    percent.clone(),
                ];
                for detail in details {
                    if let Some(line) = self.line_with_bar(&prefix, &detail, fraction) {
                        return line;
                    }
                }
                format!("{prefix} {percent}")
            }
            None => {
                let full_detail = format!("{downloaded_text}  ({rate_text})");
                let full_line = self.spinner_line(now, Some(full_detail));
                if full_line.width() <= terminal_width() {
                    return full_line;
                }
                self.spinner_line(now, Some(downloaded_text))
            }
        }
    }

    fn item_line(&self, completed: u64, total: u64, detail: &str) -> String {
        let fraction = if total == 0 {
            1.0
        } else {
            (completed as f64 / total as f64).clamp(0.0, 1.0)
        };
        let percent = format!("{:.0}%", fraction * 100.0);
        let prefix = self.label_prefix();
        let details = if detail.is_empty() {
            vec![percent.clone(), String::new()]
        } else {
            vec![
                format!("{percent}  {detail}"),
                detail.to_owned(),
                percent.clone(),
            ]
        };
        for detail in details {
            if let Some(line) = self.line_with_bar(&prefix, &detail, fraction) {
                return line;
            }
        }
        format!("{prefix} {percent}")
    }

    fn line_with_bar(&self, prefix: &str, detail: &str, fraction: f64) -> Option<String> {
        let width = terminal_width();
        let detail_width = detail.width();
        let overhead = if detail.is_empty() { 3 } else { 4 };
        let available = width.saturating_sub(prefix.width() + detail_width + overhead);
        if available >= MIN_BAR_WIDTH {
            let bar_width = available.min(MAX_BAR_WIDTH);
            let bar = progress_bar(fraction, bar_width);
            if detail.is_empty() {
                return Some(format!("{prefix} [{bar}]"));
            }
            return Some(format!("{prefix} [{bar}] {detail}"));
        }
        let plain = if detail.is_empty() {
            prefix.to_owned()
        } else {
            format!("{prefix} {detail}")
        };
        (plain.width() <= width).then_some(plain)
    }

    fn done_line(&self, done_label: &str) -> String {
        let preferred = format!("{} ✓ {done_label}", self.stage_prefix());
        let compact = format!("{} ✓", self.stage_prefix());
        first_fitting_line(&[preferred, compact])
    }

    fn draw(&mut self, line: &str, now: Instant) {
        if !self.active_line {
            ACTIVE_BARS.fetch_add(1, Ordering::Relaxed);
        }
        let mut stderr = io::stderr().lock();
        let _ = queue!(stderr, MoveToColumn(0), Clear(ClearType::CurrentLine));
        let _ = write!(stderr, "{line}");
        let _ = stderr.flush();
        self.active_line = true;
        self.last_render = Some(now);
    }

    fn write_final_line(&mut self, line: &str) {
        let mut stderr = io::stderr().lock();
        let _ = queue!(stderr, MoveToColumn(0), Clear(ClearType::CurrentLine));
        let _ = writeln!(stderr, "{line}");
        let _ = stderr.flush();
        self.mark_inactive();
    }

    fn clear_line(&mut self) {
        let mut stderr = io::stderr().lock();
        let _ = queue!(stderr, MoveToColumn(0), Clear(ClearType::CurrentLine));
        let _ = writeln!(stderr);
        let _ = stderr.flush();
        self.mark_inactive();
    }

    fn mark_inactive(&mut self) {
        if self.active_line {
            self.active_line = false;
            ACTIVE_BARS.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

impl Drop for CliStatusBar {
    fn drop(&mut self) {
        if self.active_line {
            self.clear_line();
        }
    }
}

#[expect(
    clippy::exit,
    reason = "an interrupted update or uninstall must end with the shell's SIGINT status"
)]
fn exit_after_interrupt() -> ! {
    std::process::exit(130)
}

fn install_interrupt_cleanup() {
    INTERRUPT_CLEANUP_ONCE.call_once(|| {
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async {
                if tokio::signal::ctrl_c().await.is_ok() {
                    if ACTIVE_BARS.load(Ordering::Relaxed) > 0 {
                        let mut stderr = io::stderr().lock();
                        let _ = queue!(stderr, MoveToColumn(0), Clear(ClearType::CurrentLine));
                        let _ = writeln!(stderr);
                        let _ = stderr.flush();
                    }
                    exit_after_interrupt();
                }
            });
        }
    });
}

pub(crate) fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS.get(unit).copied().unwrap_or("TB"))
}

fn progress_bar(fraction: f64, width: usize) -> String {
    let filled = ((fraction.clamp(0.0, 1.0) * width as f64).round() as usize).min(width);
    format!("{}{}", "█".repeat(filled), "░".repeat(width - filled))
}

fn terminal_width() -> usize {
    crossterm::terminal::size().map_or(FALLBACK_WIDTH, |(columns, _)| {
        usize::from(columns).saturating_sub(1).max(1)
    })
}

fn first_fitting_line(lines: &[String]) -> String {
    let width = terminal_width();
    for line in lines {
        if line.width() <= width {
            return line.clone();
        }
    }
    lines.last().cloned().unwrap_or_default()
}
