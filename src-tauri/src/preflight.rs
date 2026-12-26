//! Checks shown on the Play page before a launch. They only read host state and never
//! block a launch. What does is in [`crate::play_state`].

use crate::adapters::Adapter;
use crate::tools::Tools;
use serde::Serialize;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

const GIB: u64 = 1024 * 1024 * 1024;
/// A 19-minute CNF session peaked at 21.7 GiB of a 24 GiB device including about 3 GiB the
/// idle desktop holds, so the game needs roughly 19 GiB to itself. Warn once other
/// applications hold more than 4 GiB.
const VRAM_IN_USE_WARNING: u64 = 4 * GIB;
/// The same session used about 4 GiB of scope memory plus 3 GiB of GTT, which is system RAM.
const RAM_AVAILABLE_WARNING: u64 = 8 * GIB;
const BTN_JOYSTICK: usize = 0x120;
const BTN_GAMEPAD: usize = 0x130;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum State {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub id: &'static str,
    pub label: &'static str,
    pub state: State,
    pub detail: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheDetails {
    pub bytes: u64,
    pub files: u64,
    /// Newest modification time in the cache, in seconds since the epoch.
    pub updated: Option<u64>,
}

fn gib(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / GIB as f64)
}

/// Walks a cache tree once for its size, file count and newest write. Never follows links.
pub fn cache_details(root: &Path) -> Option<CacheDetails> {
    if !fs::symlink_metadata(root).ok()?.is_dir() {
        return None;
    }
    let mut details = CacheDetails::default();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_dir() {
                pending.push(entry.path());
            } else if metadata.is_file() {
                details.files += 1;
                details.bytes += metadata.blocks() * 512;
                let modified = metadata.mtime().max(0) as u64;
                details.updated = Some(details.updated.map_or(modified, |v| v.max(modified)));
            }
        }
    }
    Some(details)
}

/// Names of input devices that report gamepad or joystick buttons in `/proc/bus/input/devices`.
/// Joystick handlers (`js*`) need the optional joydev module, so the key bitmap is the source.
pub fn controllers(devices: &str) -> Vec<String> {
    let mut found = vec![];
    for block in devices.split("\n\n") {
        let mut name = None;
        let mut keys = None;
        for line in block.lines() {
            if let Some(value) = line.strip_prefix("N: Name=") {
                name = Some(value.trim_matches('"').to_owned());
            } else if let Some(value) = line.strip_prefix("B: KEY=") {
                keys = Some(value.to_owned());
            }
        }
        let (Some(name), Some(keys)) = (name, keys) else {
            continue;
        };
        // Words are printed most significant first, one per kernel `long`.
        let words: Vec<u64> = keys
            .split_whitespace()
            .rev()
            .filter_map(|word| u64::from_str_radix(word, 16).ok())
            .collect();
        let has = |bit: usize| {
            words
                .get(bit / 64)
                .is_some_and(|word| word & (1 << (bit % 64)) != 0)
        };
        if (has(BTN_GAMEPAD) || has(BTN_JOYSTICK)) && !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// The files a runtime needs that are not in the game folder.
pub fn lacking_game_files(adapter: &Adapter, game_directory: &Path) -> Vec<String> {
    adapter
        .required_files
        .iter()
        .filter(|file| !game_directory.join(file.as_str()).is_file())
        .cloned()
        .collect()
}

pub fn controller(devices: Option<&str>) -> Check {
    let names = devices.map(controllers).unwrap_or_default();
    let (state, detail) = match names.as_slice() {
        [] => (
            State::Warn,
            "No controller detected. Turn it on before launching. Keyboard and mouse still work."
                .to_owned(),
        ),
        [one] => (State::Ok, one.clone()),
        [first, rest @ ..] => (State::Ok, format!("{first} and {} more", rest.len())),
    };
    Check {
        id: "controller",
        label: "Controller",
        state,
        detail,
    }
}

pub fn memory(meminfo: Option<&str>) -> Check {
    let available = meminfo.and_then(crate::telemetry::available_memory);
    let (state, detail) = match available {
        Some(bytes) if bytes < RAM_AVAILABLE_WARNING => (
            State::Warn,
            format!(
                "Only {} free. Close other applications to avoid stutter.",
                gib(bytes)
            ),
        ),
        Some(bytes) => (State::Ok, format!("{} free", gib(bytes))),
        None => (State::Warn, "Could not read available memory".to_owned()),
    };
    Check {
        id: "memory",
        label: "System memory",
        state,
        detail,
    }
}

pub fn video_memory(device: Option<&crate::gpu::GpuDevice>, tools: &Tools) -> Check {
    // Short allocation spikes are common, so the lowest of three readings is used.
    let lowest = device.and_then(|device| {
        let mut lowest = device.memory_now(tools)?;
        for _ in 0..2 {
            std::thread::sleep(std::time::Duration::from_millis(150));
            lowest = device
                .memory_now(tools)
                .map_or(lowest, |now| now.min(lowest));
        }
        Some(lowest)
    });
    let (state, detail) = match lowest {
        Some((used, total)) if used > VRAM_IN_USE_WARNING => (
            State::Warn,
            format!(
                "Other apps hold {} of {}. Close browsers and video players to give the game room.",
                gib(used),
                gib(total)
            ),
        ),
        Some((used, total)) => (
            State::Ok,
            format!("{} of {} free", gib(total.saturating_sub(used)), gib(total)),
        ),
        // Nothing is wrong and there is nothing to do about it.
        None => (
            State::Ok,
            "Your graphics driver does not say how much is free".to_owned(),
        ),
    };
    Check {
        id: "vram",
        label: "GPU memory",
        state,
        detail,
    }
}

pub fn shader_cache(adapter: &Adapter, status: &str, details: Option<&CacheDetails>) -> Check {
    let size = details
        .filter(|details| details.files > 0)
        .map(|details| format!("{} in {} files", gib(details.bytes), details.files));
    let (state, detail) = match status {
        "Synthetic" => (State::Ok, "Synthetic cache".to_owned()),
        "Present" => (State::Ok, size.unwrap_or_else(|| "Ready".to_owned())),
        "Incompatible" => (
            State::Fail,
            format!(
                "Not built for {}. The cache marker does not match.",
                adapter.cache_compatibility
            ),
        ),
        crate::adapters::OWN_CACHE => (
            State::Ok,
            "The runtime keeps its own shader cache.".to_owned(),
        ),
        _ => (
            State::Warn,
            "Not warmed yet. Expect stutter while shaders compile during the first minutes."
                .to_owned(),
        ),
    };
    Check {
        id: "cache",
        label: "Shader cache",
        state,
        detail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICES: &str = "I: Bus=0003 Vendor=045e Product=0b12 Version=0511
N: Name=\"Microsoft Xbox Controller\"
H: Handlers=event21
B: EV=20001b
B: KEY=7cdb000000000000 0 0 0 0

I: Bus=0003 Vendor=3537 Product=100b Version=0111
N: Name=\"GameSir-Cyclone 2 Consumer Control\"
H: Handlers=kbd event4
B: EV=1f
B: KEY=3f000303ff 0 0 483ffff17aff32d bfd4444600000000 1 130ff38b17c007 ffff7bfad971dfff febeffdfffefffff fffffffffffffffe

I: Bus=0003 Vendor=046d Product=4099 Version=0111
N: Name=\"Logitech G502 LIGHTSPEED Wireless Gaming Mouse\"
H: Handlers=event2 mouse1
B: EV=17
B: KEY=1f0000 0 0 0 0
";

    #[test]
    fn controllers_are_found_by_gamepad_buttons_not_by_name() {
        assert_eq!(controllers(DEVICES), ["Microsoft Xbox Controller"]);
        assert!(controllers("").is_empty());
        assert_eq!(controller(None).state, State::Warn);
        assert_eq!(
            controller(Some(DEVICES)).detail,
            "Microsoft Xbox Controller"
        );
    }

    fn gpu(path: &Path) -> crate::gpu::GpuDevice {
        crate::gpu::GpuDevice {
            id: "test".into(),
            name: "Test GPU".into(),
            vendor: crate::gpu::GpuVendor::Amd,
            driver: Some("amdgpu".into()),
            render_node: None,
            device_path: Some(path.to_path_buf()),
            vram_bytes: None,
        }
    }

    #[test]
    fn memory_and_video_memory_warn_at_their_thresholds() {
        assert_eq!(memory(Some("MemAvailable: 17488192 kB\n")).state, State::Ok);
        assert_eq!(
            memory(Some("MemAvailable: 4000000 kB\n")).state,
            State::Warn
        );
        assert_eq!(memory(None).state, State::Warn);
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("mem_info_vram_total"),
            (24 * GIB).to_string(),
        )
        .unwrap();
        fs::write(dir.path().join("mem_info_vram_used"), (3 * GIB).to_string()).unwrap();
        let mut device = gpu(dir.path());
        let tools = Tools::default().in_system(dir.path().into());
        let check = video_memory(Some(&device), &tools);
        assert_eq!(check.state, State::Ok);
        assert_eq!(check.detail, "21.0 GiB of 24.0 GiB free");
        fs::write(dir.path().join("mem_info_vram_used"), (6 * GIB).to_string()).unwrap();
        assert_eq!(video_memory(Some(&device), &tools).state, State::Warn);
        // What cannot be read is no reason for a warning.
        for unknown in [None, Some(&gpu(&dir.path().join("missing")))] {
            let check = video_memory(unknown, &tools);
            assert_eq!(check.state, State::Ok);
            assert!(check.detail.contains("does not say"), "{}", check.detail);
        }
        // NVIDIA's driver only tells its own tool.
        device.vendor = crate::gpu::GpuVendor::Nvidia;
        device.id = "0000:01:00.0".into();
        let check = video_memory(Some(&device), &tools);
        assert!(check.detail.contains("does not say"), "{}", check.detail);
        let tool = dir.path().join("nvidia-smi");
        let says = |line: &str| {
            crate::tools::tests::program(
                &tool,
                &format!("#!/bin/sh\n[ \"$1\" = --id=0000:01:00.0 ] && echo '{line}'\n"),
            );
            video_memory(Some(&device), &tools)
        };
        assert_eq!(says("1024, 16384").detail, "15.0 GiB of 16.0 GiB free");
        assert_eq!(says("9216, 16384").state, State::Warn);
        assert!(says("[N/A], [N/A]").detail.contains("does not say"));
    }

    #[test]
    fn game_files_are_missed_by_name() {
        let adapter = crate::adapters::roster(false).remove(0);
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("GTA6-Build")).unwrap();
        fs::write(dir.path().join("GTA6-Build/shaders.rpf"), b"x").unwrap();
        assert_eq!(
            lacking_game_files(&adapter, dir.path()),
            ["GTA6-Build/game_scarlett_master.exe"]
        );
        fs::write(dir.path().join("GTA6-Build/game_scarlett_master.exe"), b"x").unwrap();
        assert!(lacking_game_files(&adapter, dir.path()).is_empty());
    }

    #[test]
    fn cache_details_count_files_and_skip_links() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("shaders")).unwrap();
        fs::write(dir.path().join("shaders/a"), vec![0u8; 4096]).unwrap();
        std::os::unix::fs::symlink("/etc", dir.path().join("link")).unwrap();
        let details = cache_details(dir.path()).unwrap();
        assert_eq!(details.files, 1);
        assert!(details.bytes >= 4096 && details.updated.is_some());
        assert!(cache_details(&dir.path().join("link")).is_none());
    }
}
