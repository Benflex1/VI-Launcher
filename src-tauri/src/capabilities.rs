//! Host capability detection.
//!
//! Capabilities are facts about the host. Whether one is *required* is decided
//! per runtime by its manifest and by the execution mode, so a missing
//! optional feature never blocks a standard launch.

use crate::{gpu::GpuDevice, platform, storage, tools::Tools};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

pub const DISPLAY: &str = "display";
pub const WAYLAND: &str = "wayland";
pub const X11: &str = "x11";
pub const AUDIO: &str = "audio";
pub const SYSTEMD: &str = "systemd";
pub const CGROUP: &str = "cgroup";
pub const BUBBLEWRAP: &str = "bubblewrap";
pub const NTSYNC: &str = "ntsync";
pub const PROTON: &str = "proton";
pub const GPU: &str = "gpu";
pub const TRAY: &str = "tray";
pub const POWER_PROFILE: &str = "powerProfile";
pub const KEEP_AWAKE: &str = "keepAwake";

pub const KNOWN: &[&str] = &[
    DISPLAY,
    WAYLAND,
    X11,
    AUDIO,
    SYSTEMD,
    CGROUP,
    BUBBLEWRAP,
    NTSYNC,
    PROTON,
    GPU,
    TRAY,
    POWER_PROFILE,
    KEEP_AWAKE,
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capability {
    pub id: &'static str,
    pub label: &'static str,
    pub available: bool,
    pub detail: String,
    /// What the user can do when the capability is unavailable.
    pub hint: &'static str,
}

/// Plain-language recovery step for each capability. Most are optional; the
/// wording says when a feature only matters for one execution mode.
pub fn fix_hint(id: &str) -> &'static str {
    match id {
        DISPLAY => "Start VI Launcher from a graphical desktop session (Wayland or X11).",
        WAYLAND => "Log in to a Wayland session, or choose a runtime that also works on X11.",
        X11 => "Log in to an X11 session, or enable XWayland in your desktop settings.",
        AUDIO => "Install and start PipeWire (with its PulseAudio bridge) or PulseAudio.",
        SYSTEMD => {
            "Log in to a desktop session with a systemd user manager. Some runtimes need it, and so does \"execution\": \"managed\" in host.json."
        }
        CGROUP => {
            "Only needed for memory limits when host.json sets \"execution\": \"managed\". Enable the cgroup v2 memory controller, or remove that setting."
        }
        BUBBLEWRAP => {
            "Install the \"bubblewrap\" package, or set tools.bwrap in host.json. Blocking the game's network needs it, and so does \"execution\": \"sandboxed\"."
        }
        NTSYNC => "Optional. Load the ntsync kernel module (Linux 6.14 or newer).",
        PROTON => {
            "Optional. Install Proton through Steam or ProtonUp-Qt, or set \"proton\" in host.json."
        }
        GPU => {
            "Install your graphics driver (Mesa for AMD and Intel, the proprietary driver for NVIDIA)."
        }
        TRAY => {
            "Optional. Install libayatana-appindicator (or libappindicator3) and busctl (systemd), and use a desktop with a system tray."
        }
        POWER_PROFILE => "Optional. Install power-profiles-daemon.",
        KEEP_AWAKE => "Optional. Install systemd (systemd-inhibit) or KDE's kde-inhibit.",
        _ => "",
    }
}

fn capability(
    id: &'static str,
    label: &'static str,
    available: bool,
    detail: impl Into<String>,
) -> Capability {
    Capability {
        id,
        label,
        available,
        detail: detail.into(),
        hint: fix_hint(id),
    }
}

#[derive(Clone, Debug, Default)]
pub struct HostCapabilities {
    items: Vec<Capability>,
}

impl HostCapabilities {
    pub fn detect(tools: &Tools, gpus: &[GpuDevice], proton: Option<&Path>) -> Self {
        let runtime = platform::runtime_dir(platform::current_uid());
        let wayland_display = std::env::var("WAYLAND_DISPLAY")
            .ok()
            .filter(|value| !value.is_empty());
        let wayland = wayland_display
            .as_deref()
            .filter(|name| !name.contains('/') && *name != "." && *name != "..")
            .is_some_and(|name| storage::socket(&runtime.join(name)));
        let x11 = std::env::var("DISPLAY").is_ok_and(|value| !value.is_empty());
        let desktop = cfg!(windows) || wayland || x11;
        let desktop_detail = if cfg!(windows) {
            "Windows desktop session"
        } else if wayland || x11 {
            "Wayland or X11 session detected"
        } else {
            "No graphical session detected"
        };
        let pulse = storage::socket(&runtime.join("pulse/native"));
        let pipewire = storage::socket(&runtime.join("pipewire-0"));
        let alsa = Path::new("/dev/snd").exists();
        let audio_systems: Vec<&str> = [
            ("PulseAudio", pulse),
            ("PipeWire", pipewire),
            ("ALSA", alsa),
        ]
        .into_iter()
        .filter_map(|(name, present)| present.then_some(name))
        .collect();
        let audio = !audio_systems.is_empty();
        let audio_detail = if audio {
            format!("Available: {}", audio_systems.join(", "))
        } else {
            "No PulseAudio, PipeWire or ALSA device detected".to_owned()
        };
        let systemd = storage::socket(&runtime.join("bus"))
            && tools.find("systemctl").is_some()
            && tools.find("systemd-run").is_some();
        let cgroup = fs::read_to_string("/sys/fs/cgroup/cgroup.controllers")
            .is_ok_and(|controllers| controllers.split_whitespace().any(|name| name == "memory"));
        let bubblewrap = tools.find("bwrap");
        let ntsync = Path::new("/dev/ntsync").exists();
        let gpu = gpus.iter().any(|device| {
            device
                .render_node
                .as_ref()
                .is_some_and(|node| node.exists())
        });
        let tray_bus = tools.find("busctl");
        let tray_library = crate::tray::appindicator_library();
        let tray_detail = match (&tray_bus, tray_library) {
            (Some(busctl), Some(library)) => format!("{}, {library}", busctl.display()),
            (Some(_), None) => "libayatana-appindicator3 or libappindicator3 not found".to_owned(),
            (None, Some(_)) => "busctl not found".to_owned(),
            (None, None) => {
                "busctl and libayatana-appindicator3 or libappindicator3 not found".to_owned()
            }
        };
        let power_profile = tools.find("powerprofilesctl");
        let keep_awake = tools
            .find("kde-inhibit")
            .or_else(|| tools.find("systemd-inhibit"));
        let detail = |found: &Option<PathBuf>| match found {
            Some(path) => path.display().to_string(),
            None => "not found".to_owned(),
        };
        Self {
            items: vec![
                capability(DISPLAY, "Display", desktop, desktop_detail),
                capability(
                    WAYLAND,
                    "Wayland",
                    wayland,
                    if wayland {
                        "Wayland socket available"
                    } else {
                        "WAYLAND_DISPLAY is missing or has no socket"
                    },
                ),
                capability(
                    X11,
                    "X11",
                    x11,
                    if x11 {
                        "DISPLAY is set"
                    } else {
                        "DISPLAY is not set"
                    },
                ),
                capability(AUDIO, "Audio", audio, audio_detail),
                capability(
                    SYSTEMD,
                    "systemd user session",
                    systemd,
                    if systemd {
                        "User manager, systemctl and systemd-run available"
                    } else {
                        "User bus, systemctl or systemd-run is unavailable"
                    },
                ),
                capability(
                    CGROUP,
                    "cgroup v2 memory",
                    cgroup,
                    if cgroup {
                        "Memory controller available"
                    } else {
                        "Memory cgroup controller is unavailable"
                    },
                ),
                capability(
                    BUBBLEWRAP,
                    "Bubblewrap",
                    bubblewrap.is_some(),
                    detail(&bubblewrap),
                ),
                capability(
                    NTSYNC,
                    "ntsync",
                    ntsync,
                    if ntsync {
                        "/dev/ntsync available"
                    } else {
                        "/dev/ntsync is unavailable (kernel or module)"
                    },
                ),
                capability(
                    PROTON,
                    "Proton",
                    proton.is_some(),
                    proton.map_or_else(
                        || "No Proton installation found".to_owned(),
                        |path| path.display().to_string(),
                    ),
                ),
                capability(
                    GPU,
                    "GPU",
                    gpu,
                    format!("{} GPU device(s) detected", gpus.len()),
                ),
                capability(
                    TRAY,
                    "System tray",
                    tray_bus.is_some() && tray_library.is_some(),
                    tray_detail,
                ),
                capability(
                    POWER_PROFILE,
                    "Performance profile",
                    power_profile.is_some(),
                    detail(&power_profile),
                ),
                capability(
                    KEEP_AWAKE,
                    "Keep awake",
                    keep_awake.is_some(),
                    detail(&keep_awake),
                ),
            ],
        }
    }

    #[cfg(test)]
    pub fn from_items(items: Vec<Capability>) -> Self {
        Self { items }
    }

    pub fn items(&self) -> &[Capability] {
        &self.items
    }

    pub fn get(&self, id: &str) -> Option<&Capability> {
        self.items.iter().find(|item| item.id == id)
    }

    #[cfg(test)]
    pub fn available(&self, id: &str) -> bool {
        self.get(id).is_some_and(|item| item.available)
    }

    /// Human-readable reasons for every missing or unknown requirement.
    pub fn missing(&self, ids: &[&str]) -> Vec<String> {
        ids.iter()
            .filter_map(|id| match self.get(id) {
                Some(item) if !item.available => Some(format!("{}: {}", item.label, item.detail)),
                Some(_) => None,
                None if KNOWN.contains(id) => Some(format!("{id}: not detected on this host")),
                None => Some(format!("{id}: unknown capability (update VI Launcher)")),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &'static str, available: bool) -> Capability {
        capability(
            id,
            id,
            available,
            if available { "ready" } else { "missing" },
        )
    }

    #[test]
    fn every_known_capability_explains_how_to_fix_it() {
        for id in KNOWN {
            assert!(!fix_hint(id).is_empty(), "{id} has no hint");
        }
        assert!(fix_hint("future-capability").is_empty());
        assert!(fix_hint(BUBBLEWRAP).contains("host.json"));
        assert_eq!(item(AUDIO, false).hint, fix_hint(AUDIO));
    }

    #[test]
    fn availability_and_unknown_requirements_are_reported_distinctly() {
        let caps = HostCapabilities::from_items(vec![item(WAYLAND, true), item(AUDIO, false)]);
        assert!(caps.available(WAYLAND));
        assert!(!caps.available(AUDIO));
        assert!(!caps.available("not-a-capability"));
        let missing = caps.missing(&[WAYLAND, AUDIO, "not-a-capability"]);
        assert_eq!(missing.len(), 2);
        assert!(missing[0].contains("audio") && missing[0].contains("missing"));
        assert!(missing[1].contains("unknown capability"));
    }

    #[test]
    #[ignore = "reads the live host session and device state"]
    fn live_host_capabilities() {
        let tools = Tools::default();
        let gpus = crate::gpu::enumerate();
        let caps = HostCapabilities::detect(&tools, &gpus, None);
        for item in caps.items() {
            println!(
                "{}: {} · {}",
                item.id,
                if item.available {
                    "available"
                } else {
                    "unavailable"
                },
                item.detail
            );
        }
    }
}
