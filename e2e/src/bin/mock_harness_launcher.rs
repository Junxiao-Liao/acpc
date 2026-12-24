fn main() {
    let executable = std::env::current_exe().unwrap_or_default();
    let name = executable
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if name == "mock-local-acp" {
        return;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let valid = if name == "mock-subcmd" {
        args.first().is_some_and(|arg| arg == "acp")
    } else if name == "mock-bare" {
        args.is_empty()
    } else {
        false
    };
    if !valid {
        std::process::exit(1);
    }
    let status = std::process::Command::new(acpc_e2e::target_binary("fake_acp"))
        .status()
        .unwrap_or_else(|_| std::process::exit(1));
    std::process::exit(status.code().unwrap_or(1));
}
