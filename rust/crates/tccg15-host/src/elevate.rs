//! Elevation helpers.

use tccg15_win::sys;

use crate::cli::Cli;

pub fn should_elevate(cli: &Cli) -> bool {
    !cli.simulate
        && !cli.safe_mode
        && !cli.no_elevate
        && !cli.elevated
        && !sys::is_admin()
        && !cli.diagnostics
}

/// Relaunch elevated with the same flags plus `--elevated`. Returns true when a
/// new process may have started (the caller should exit).
pub fn relaunch(cli: &Cli) -> bool {
    let mut args: Vec<String> = Vec::new();
    if cli.simulate {
        args.push("--simulate".into());
    }
    if cli.minimized {
        args.push("--minimized".into());
    }
    if cli.safe_mode {
        args.push("--safe-mode".into());
    }
    if cli.perf {
        args.push("--perf".into());
    }
    args.push("--elevated".into());
    let joined = args
        .iter()
        .map(|a| {
            if a.contains(' ') {
                format!("\"{a}\"")
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    sys::elevate_self(core::ptr::null_mut(), &joined)
}
