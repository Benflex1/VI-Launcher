//! Optional host-side tweaks held for the length of a gameplay session. They run outside
//! the game sandbox and never change the reviewed wrappers.
//!
//! Each hold is a desktop tool (`kde-inhibit`, `systemd-inhibit` or `powerprofilesctl`)
//! that keeps its setting while a child command runs. That child is this launcher in
//! `--hold` mode, which exits as soon as the launcher process does, so a crash can never
//! leave the screen inhibited or the performance profile on.

use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const KDE_INHIBIT: &str = "/usr/bin/kde-inhibit";
const SYSTEMD_INHIBIT: &str = "/usr/bin/systemd-inhibit";
const POWERPROFILESCTL: &str = "/usr/bin/powerprofilesctl";
pub const HOLD_FLAG: &str = "--hold";

pub fn keep_awake_available() -> bool {
    Path::new(KDE_INHIBIT).is_file() || Path::new(SYSTEMD_INHIBIT).is_file()
}

pub fn performance_available() -> bool {
    Path::new(POWERPROFILESCTL).is_file()
}

/// The tool and arguments that keep the screen awake. KDE ignores logind idle inhibitors,
/// so `kde-inhibit` comes first. It registers with the freedesktop ScreenSaver and
/// PowerManagement services that PowerDevil honors.
fn keep_awake_command() -> Option<(&'static str, Vec<&'static str>)> {
    if Path::new(KDE_INHIBIT).is_file() {
        Some((KDE_INHIBIT, vec!["--screenSaver", "--power"]))
    } else if Path::new(SYSTEMD_INHIBIT).is_file() {
        Some((
            SYSTEMD_INHIBIT,
            vec![
                "--what=idle:sleep",
                "--who=VI Launcher",
                "--why=Game session",
                "--mode=block",
            ],
        ))
    } else {
        None
    }
}

fn performance_command() -> Option<(&'static str, Vec<&'static str>)> {
    performance_available().then(|| {
        (
            POWERPROFILESCTL,
            vec![
                "launch",
                "--profile",
                "performance",
                "--reason",
                "VI Launcher game session",
                "--appid",
                "vi-launcher",
                "--",
            ],
        )
    })
}

/// Holds that end when this value is dropped.
#[derive(Default)]
pub struct Holds {
    children: Vec<Child>,
    pub performance: bool,
}

impl Holds {
    /// Starts the requested holds. Returns the holds plus a message for each one that could
    /// not start. A failed hold never prevents the session itself.
    pub fn start(keep_awake: bool, performance: bool) -> (Self, Vec<String>) {
        match std::env::current_exe() {
            Ok(helper) => Self::start_with(&helper, keep_awake, performance),
            Err(error) => (
                Self::default(),
                vec![format!("Could not start session holds: {error}")],
            ),
        }
    }

    /// `helper` is a launcher binary that understands `--hold`.
    fn start_with(helper: &Path, keep_awake: bool, performance: bool) -> (Self, Vec<String>) {
        let mut holds = Self::default();
        let mut problems = vec![];
        let requests = [
            (keep_awake, keep_awake_command(), "keep the screen awake"),
            (
                performance,
                performance_command(),
                "hold the performance power profile",
            ),
        ];
        let mut started = vec![];
        for (index, (wanted, command, purpose)) in requests.into_iter().enumerate() {
            if !wanted {
                continue;
            }
            let Some((program, args)) = command else {
                problems.push(format!(
                    "Could not {purpose}: the desktop tool is not installed."
                ));
                continue;
            };
            match spawn_hold(helper, program, &args) {
                Ok(child) => started.push((index, child, purpose)),
                Err(error) => problems.push(format!("Could not {purpose}: {error}")),
            }
        }
        // A tool that rejects the request, such as an unavailable profile, exits at once.
        if !started.is_empty() {
            std::thread::sleep(Duration::from_millis(300));
        }
        for (index, mut child, purpose) in started {
            match child.try_wait() {
                Ok(None) => {
                    holds.performance |= index == 1;
                    holds.children.push(child);
                }
                _ => problems.push(format!("Could not {purpose}: the desktop tool exited.")),
            }
        }
        (holds, problems)
    }
}

impl Drop for Holds {
    fn drop(&mut self) {
        for child in &mut self.children {
            // Each hold leads its own process group, so the tool and its helper both end.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGTERM);
            }
            let _ = child.wait();
        }
    }
}

fn spawn_hold(helper: &Path, program: &str, args: &[&str]) -> std::io::Result<Child> {
    Command::new(program)
        .args(args)
        .arg(helper)
        .arg(HOLD_FLAG)
        .arg(std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
}

/// `--hold <pid>`: blocks until that process exits. Uses a pidfd, so a reused PID cannot
/// keep a hold alive.
pub fn hold_until_exit(pid: &str) {
    let Ok(pid) = pid.parse::<libc::pid_t>() else {
        return;
    };
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) } as libc::c_int;
    if fd < 0 {
        return;
    }
    let mut poll = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        let ready = unsafe { libc::poll(&mut poll, 1, -1) };
        if ready > 0 || std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            break;
        }
    }
    unsafe {
        libc::close(fd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn hold_returns_when_the_watched_process_exits() {
        let mut child = Command::new("/usr/bin/sleep").arg("0.3").spawn().unwrap();
        let pid = child.id().to_string();
        let started = Instant::now();
        let waiter = std::thread::spawn(move || hold_until_exit(&pid));
        child.wait().unwrap();
        waiter.join().unwrap();
        assert!(started.elapsed() < Duration::from_secs(5));
        // An invalid or vanished PID returns at once instead of blocking forever.
        hold_until_exit("not-a-pid");
        hold_until_exit("999999999");
    }

    /// Needs a desktop session and a built launcher binary:
    /// `cargo build && cargo test -- --ignored live_holds`.
    #[test]
    #[ignore]
    fn live_holds_apply_and_release() {
        let read = |args: &[&str]| {
            String::from_utf8(
                Command::new("/usr/bin/busctl")
                    .args(args)
                    .output()
                    .unwrap()
                    .stdout,
            )
            .unwrap()
        };
        let inhibitions = || {
            read(&[
                "--user",
                "get-property",
                "org.kde.Solid.PowerManagement",
                "/org/kde/Solid/PowerManagement/PolicyAgent",
                "org.kde.Solid.PowerManagement.PolicyAgent",
                "ActiveInhibitions",
            ])
        };
        let profile = || {
            String::from_utf8(
                Command::new(POWERPROFILESCTL)
                    .arg("get")
                    .output()
                    .unwrap()
                    .stdout,
            )
            .unwrap()
        };
        // The test harness cannot act as the helper, so use the built launcher next to it.
        let helper = std::env::current_exe()
            .unwrap()
            .parent()
            .and_then(Path::parent)
            .unwrap()
            .join("vi-launcher");
        let (holds, problems) = Holds::start_with(&helper, true, true);
        assert!(problems.is_empty(), "{problems:?}");
        assert!(holds.performance);
        // PowerDevil applies new inhibitions after a short delay.
        std::thread::sleep(Duration::from_secs(7));
        assert_eq!(profile().trim(), "performance");
        // kde-inhibit names the hold after the helper binary.
        let ours = |text: String| text.contains("vi-launcher") || text.contains("vi_launcher");
        assert!(ours(inhibitions()), "{}", inhibitions());
        drop(holds);
        std::thread::sleep(Duration::from_secs(7));
        assert_ne!(profile().trim(), "performance");
        assert!(!ours(inhibitions()));
    }
}
