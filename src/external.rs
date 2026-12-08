//! Other programs: terminal, editor, the system's default app. Platform differences live here.

use std::{path::Path, process::Command};

/// Start a program without waiting for it; reap it on a thread so no zombie is left behind.
fn spawn(cmd: &str, args: &[&str], dir: &Path) -> bool {
    Command::new(cmd).args(args).current_dir(dir).spawn().map(|mut c| std::thread::spawn(move || c.wait())).is_ok()
}

/// A command line from config.json, split on whitespace, with `extra` appended.
fn run_line(line: &str, extra: &[&str], dir: &Path) -> bool {
    let d = dir.to_string_lossy();
    let args: Vec<String> = line.split_whitespace().map(|a| a.replace("{dir}", &d)).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).chain(extra.iter().copied()).collect();
    args.split_first().is_some_and(|(c, rest)| spawn(c, rest, dir))
}

/// `custom` is the `terminal` setting; without it the platform's usual terminals are tried in turn.
pub fn terminal(custom: Option<&str>, dir: &Path) -> bool {
    if let Some(line) = custom {
        return run_line(line, &[], dir);
    }
    let d = dir.to_string_lossy();
    #[cfg(target_os = "macos")]
    return spawn("open", &["-a", "Terminal", &d], dir);
    #[cfg(windows)]
    return spawn("cmd", &["/C", "start", "cmd"], dir);
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // single-instance terminals (ptyxis, gnome-terminal…) ignore our cwd: pass the folder explicitly
        let wd = format!("--working-directory={d}");
        let known: [(&str, &[&str]); 13] = [
            ("xdg-terminal-exec", &[]),
            ("x-terminal-emulator", &[]),
            ("ptyxis", &["--new-window", &wd]),
            ("gnome-terminal", &[&wd]),
            ("kgx", &[&wd]),
            ("konsole", &["--workdir", &d]),
            ("xfce4-terminal", &[&wd]),
            ("ghostty", &[&wd]),
            ("kitty", &["--directory", &d]),
            ("alacritty", &["--working-directory", &d]),
            ("foot", &[&wd]),
            ("wezterm", &["start", "--cwd", &d]),
            ("xterm", &[]),
        ];
        let env = std::env::var("TERMINAL").ok();
        env.as_deref().map(|t| (t, &[][..])).into_iter().chain(known).any(|(c, a)| spawn(c, a, dir))
    }
}

/// `custom` is the `editor` setting (the file is appended); without it the system's default app.
pub fn editor(custom: Option<&str>, file: &Path, dir: &Path) -> bool {
    match custom {
        Some(line) => run_line(line, &[&file.to_string_lossy()], dir),
        None => open::that_detached(file).is_ok(),
    }
}
