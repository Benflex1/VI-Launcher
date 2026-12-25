//! Generic GPU enumeration.
//!
//! Every DRM render node is inspected, so a system with an integrated and a
//! discrete GPU (or an NVIDIA card next to an AMD one) is represented
//! correctly. Only the memory counters a driver actually exposes are read;
//! everything else stays `None` and the UI says so instead of guessing.

use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GpuVendor {
    Amd,
    Nvidia,
    Intel,
    Other,
}

impl GpuVendor {
    fn from_id(id: &str) -> Self {
        match id.trim() {
            "0x1002" => Self::Amd,
            "0x10de" => Self::Nvidia,
            "0x8086" => Self::Intel,
            _ => Self::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Amd => "AMD",
            Self::Nvidia => "NVIDIA",
            Self::Intel => "Intel",
            Self::Other => "GPU",
        }
    }
}

/// What decides which runtimes a graphics card can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    pub vendor: GpuVendor,
    /// The version of an AMD card's graphics core, as amdgpu reports it: 10.3
    /// is RDNA 2, 11 RDNA 3 and 12 RDNA 4. Unknown for cards before RDNA, with
    /// another driver and with a kernel before 5.18.
    pub core: Option<(u64, u64)>,
}

impl From<GpuVendor> for Card {
    fn from(vendor: GpuVendor) -> Self {
        Self { vendor, core: None }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuDevice {
    /// PCI slot when known, otherwise the render-node name.
    pub id: String,
    pub name: String,
    pub vendor: GpuVendor,
    pub driver: Option<String>,
    pub render_node: Option<PathBuf>,
    pub device_path: Option<PathBuf>,
    /// Total VRAM observed during enumeration, when the driver exposes it.
    pub vram_bytes: Option<u64>,
}

impl GpuDevice {
    fn read(&self, name: &str) -> Option<u64> {
        read_number(&self.device_path.as_ref()?.join(name))
    }

    pub fn card(&self) -> Card {
        let part = |name| self.read(&format!("ip_discovery/die/0/GC/0/{name}"));
        Card {
            vendor: self.vendor,
            core: part("major").zip(part("minor")),
        }
    }

    pub fn vram_total(&self) -> Option<u64> {
        self.read("mem_info_vram_total").or(self.vram_bytes)
    }

    pub fn vram_used(&self) -> Option<u64> {
        self.read("mem_info_vram_used")
    }

    pub fn gtt_total(&self) -> Option<u64> {
        self.read("mem_info_gtt_total")
    }

    pub fn gtt_used(&self) -> Option<u64> {
        self.read("mem_info_gtt_used")
    }

    pub fn matches(&self, value: &str) -> bool {
        let value = value.trim();
        !value.is_empty()
            && (self.id.eq_ignore_ascii_case(value)
                || self
                    .name
                    .to_ascii_lowercase()
                    .contains(&value.to_ascii_lowercase())
                || self.vendor.label().eq_ignore_ascii_case(value)
                || self.render_node.as_ref().is_some_and(|node| {
                    node.file_name()
                        .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(value))
                }))
    }
}

pub fn enumerate() -> Vec<GpuDevice> {
    enumerate_at(Path::new("/sys/class/drm"))
}

/// Enumerates render nodes below a DRM class directory. Missing or restricted
/// sysfs entries simply produce an empty list.
pub fn enumerate_at(root: &Path) -> Vec<GpuDevice> {
    let Ok(entries) = fs::read_dir(root) else {
        return vec![];
    };
    let mut found: BTreeMap<String, GpuDevice> = BTreeMap::new();
    for entry in entries.flatten() {
        let node = entry.file_name().to_string_lossy().into_owned();
        if !node.starts_with("renderD") {
            continue;
        }
        let device = entry.path().join("device");
        // sysfs exposes `device` as a symlink to the PCI device, so follow it.
        if !fs::metadata(&device).is_ok_and(|metadata| metadata.is_dir()) {
            continue;
        }
        let render_node = Some(PathBuf::from("/dev/dri").join(&node));
        let Some(gpu) = inspect(&device, render_node) else {
            continue;
        };
        // Two render nodes for one PCI device are merged into the first entry.
        found.entry(gpu.id.clone()).or_insert(gpu);
    }
    found.into_values().collect()
}

fn read_number(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn inspect(device: &Path, render_node: Option<PathBuf>) -> Option<GpuDevice> {
    let vendor_id = fs::read_to_string(device.join("vendor")).ok()?;
    let uevent = fs::read_to_string(device.join("uevent")).unwrap_or_default();
    let field = |key: &str| {
        uevent
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{key}=")))
            .map(str::to_owned)
    };
    let pci = field("PCI_SLOT_NAME");
    let driver = field("DRIVER");
    let id = pci.clone().or_else(|| {
        render_node
            .as_ref()
            .and_then(|node| node.file_name())
            .map(|name| name.to_string_lossy().into_owned())
    })?;
    let vendor = GpuVendor::from_id(&vendor_id);
    let name = fs::read_to_string(device.join("product_name"))
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .or_else(|| nvidia_name(pci.as_deref()))
        .unwrap_or_else(|| format!("{} GPU ({id})", vendor.label()));
    Some(GpuDevice {
        id,
        name,
        vendor,
        driver,
        render_node,
        device_path: Some(device.to_path_buf()),
        vram_bytes: read_number(&device.join("mem_info_vram_total")),
    })
}

fn nvidia_name(slot: Option<&str>) -> Option<String> {
    let slot = slot?;
    let text = fs::read_to_string(format!("/proc/driver/nvidia/gpus/{slot}/information")).ok()?;
    text.lines()
        .find_map(|line| {
            line.strip_prefix("Model:")
                .map(|model| model.trim().to_owned())
        })
        .filter(|model| !model.is_empty())
}

/// Selects a GPU by explicit preference, otherwise the device with the most
/// known VRAM. A preference that matches nothing returns `None` rather than
/// silently using a different GPU.
pub fn select<'a>(devices: &'a [GpuDevice], preference: Option<&str>) -> Option<&'a GpuDevice> {
    if let Some(preference) = preference {
        return devices.iter().find(|device| device.matches(preference));
    }
    devices.iter().max_by_key(|device| {
        (
            device.vendor != GpuVendor::Other,
            device.vram_total().unwrap_or(0),
            device.render_node.is_some(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_gpu(
        root: &Path,
        node: &str,
        vendor: &str,
        pci: &str,
        driver: &str,
        memory: Option<(u64, u64)>,
    ) {
        let device = root.join(node).join("device");
        fs::create_dir_all(&device).unwrap();
        fs::write(device.join("vendor"), format!("{vendor}\n")).unwrap();
        fs::write(
            device.join("uevent"),
            format!("DRIVER={driver}\nPCI_SLOT_NAME={pci}\n"),
        )
        .unwrap();
        if let Some((total, used)) = memory {
            fs::write(device.join("mem_info_vram_total"), total.to_string()).unwrap();
            fs::write(device.join("mem_info_vram_used"), used.to_string()).unwrap();
            fs::write(device.join("mem_info_gtt_total"), (total / 2).to_string()).unwrap();
            fs::write(device.join("mem_info_gtt_used"), (used / 2).to_string()).unwrap();
        }
    }

    #[test]
    fn enumerates_mixed_vendors_and_degrades_missing_metrics() {
        let root = tempfile::tempdir().unwrap();
        fake_gpu(
            root.path(),
            "renderD128",
            "0x1002",
            "0000:03:00.0",
            "amdgpu",
            Some((24 << 30, 3 << 30)),
        );
        fake_gpu(
            root.path(),
            "renderD129",
            "0x10de",
            "0000:01:00.0",
            "nvidia",
            None,
        );
        fake_gpu(
            root.path(),
            "renderD130",
            "0x8086",
            "0000:00:02.0",
            "i915",
            None,
        );
        let devices = enumerate_at(root.path());
        assert_eq!(devices.len(), 3);
        let amd = devices.iter().find(|d| d.vendor == GpuVendor::Amd).unwrap();
        assert_eq!(amd.vram_total(), Some(24 << 30));
        assert_eq!(amd.vram_used(), Some(3 << 30));
        assert_eq!(amd.gtt_used(), Some((3 << 30) / 2));
        let nvidia = devices
            .iter()
            .find(|d| d.vendor == GpuVendor::Nvidia)
            .unwrap();
        assert!(nvidia.vram_total().is_none());
        assert_eq!(nvidia.vram_used(), None);
        // Live sysfs values are read again on every call.
        fs::write(
            amd.device_path.as_ref().unwrap().join("mem_info_vram_used"),
            (5u64 << 30).to_string(),
        )
        .unwrap();
        assert_eq!(amd.vram_used(), Some(5 << 30));
    }

    #[test]
    fn multi_gpu_selection_honors_preference_and_reports_unmatched_ones() {
        let root = tempfile::tempdir().unwrap();
        fake_gpu(
            root.path(),
            "renderD128",
            "0x10de",
            "0000:01:00.0",
            "nvidia",
            None,
        );
        fake_gpu(
            root.path(),
            "renderD129",
            "0x1002",
            "0000:03:00.0",
            "amdgpu",
            Some((24 << 30, 1 << 30)),
        );
        let devices = enumerate_at(root.path());
        assert_eq!(select(&devices, None).unwrap().vendor, GpuVendor::Amd);
        assert_eq!(
            select(&devices, Some("0000:01:00.0")).unwrap().vendor,
            GpuVendor::Nvidia
        );
        assert_eq!(
            select(&devices, Some("nvidia")).unwrap().vendor,
            GpuVendor::Nvidia
        );
        assert_eq!(
            select(&devices, Some("renderD129")).unwrap().vendor,
            GpuVendor::Amd
        );
        assert!(select(&devices, Some("0000:99:00.0")).is_none());
    }

    #[test]
    fn missing_sysfs_entries_produce_an_empty_list() {
        assert!(enumerate_at(Path::new("/nonexistent/drm")).is_empty());
    }

    #[test]
    #[ignore = "reads the live DRM sysfs of this machine"]
    fn live_gpu_enumeration() {
        let devices = enumerate();
        assert!(!devices.is_empty(), "no GPU found");
        for device in &devices {
            println!(
                "{} · {} · {:?} · driver={:?} · vram={:?} used={:?} gtt={:?}",
                device.id,
                device.name,
                device.vendor,
                device.driver,
                device.vram_total(),
                device.vram_used(),
                device.gtt_used()
            );
        }
        let selected = select(&devices, None).unwrap();
        println!("selected by default: {} ({})", selected.name, selected.id);
    }
}
