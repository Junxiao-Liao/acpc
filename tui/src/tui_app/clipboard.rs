use std::io::{self, Write};
use std::process::{Command, Stdio};

const MAX_OSC52_RAW_BYTES: usize = 100_000;
const PS_CLIPBOARD_COMMAND: &str = "[Console]::InputEncoding = [System.Text.Encoding]::UTF8; Set-Clipboard -Value ([Console]::In.ReadToEnd())";

pub fn copy_text(text: &str) -> io::Result<()> {
    let osc_result = if text.len() <= MAX_OSC52_RAW_BYTES {
        write_osc52(text)
    } else {
        Ok(())
    };
    let owned = text.to_owned();
    let _ = std::thread::Builder::new()
        .name("acpc-clipboard".to_owned())
        .spawn(move || {
            let _ = try_os_clipboard(&owned);
        });
    osc_result
}

fn write_osc52(text: &str) -> io::Result<()> {
    let encoded = base64_encode(text.as_bytes());
    let mut stdout = io::stdout();
    if std::env::var_os("TMUX").is_some() {
        write!(stdout, "\x1bPtmux;\x1b\x1b]52;c;{encoded}\x07\x1b\\")?;
    } else if std::env::var("TERM")
        .map(|term| term.starts_with("screen"))
        .unwrap_or(false)
    {
        write!(stdout, "\x1bP\x1b]52;c;{encoded}\x07\x1b\\")?;
    } else {
        write!(stdout, "\x1b]52;c;{encoded}\x07")?;
    }
    stdout.flush()
}

fn try_os_clipboard(text: &str) -> bool {
    let ps_args: &[&str] = &[
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        PS_CLIPBOARD_COMMAND,
    ];
    if cfg!(target_os = "macos") {
        return run_clipboard_program("pbcopy", &[], text);
    }
    if cfg!(target_os = "windows") {
        return [("pwsh", ps_args), ("powershell", ps_args), ("clip", &[])]
            .into_iter()
            .any(|(program, args)| run_clipboard_program(program, args, text));
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_some()
        && run_clipboard_program("wl-copy", &[], text)
    {
        return true;
    }
    if std::env::var_os("DISPLAY").is_some() {
        if run_clipboard_program("xclip", &["-selection", "clipboard"], text) {
            return true;
        }
        if run_clipboard_program("xsel", &["--clipboard", "--input"], text) {
            return true;
        }
    }
    let is_wsl = std::env::var_os("WSL_DISTRO_NAME").is_some()
        || std::env::var_os("WSL_INTEROP").is_some();
    if is_wsl {
        if run_clipboard_program("powershell.exe", ps_args, text)
            || run_clipboard_program("pwsh.exe", ps_args, text)
        {
            return true;
        }
        return text.is_ascii() && run_clipboard_program("clip.exe", &[], text);
    }
    false
}

fn run_clipboard_program(program: &str, args: &[&str], text: &str) -> bool {
    let Ok(mut child) = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take()
        && stdin.write_all(text.as_bytes()).is_ok()
    {
        drop(stdin);
        if child.wait().is_ok_and(|status| status.success()) {
            return true;
        }
    }
    false
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        output.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        output.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            output.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            output.push('=');
        }
        if chunk.len() > 2 {
            output.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            output.push('=');
        }
    }
    output
}
