//! Generic GPU enumeration.
//!
//! Every DRM render node is inspected, so a system with an integrated and a
//! discrete GPU (or an NVIDIA card next to an AMD one) is represented
//! correctly. Only the memory counters a driver actually exposes are read;
//! everything else stays `None` and the UI says so instead of guessing.

use crate::tools::Tools;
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

    /// Whether the processor contains it. `None` when that cannot be told.
    pub fn integrated(&self) -> Option<bool> {
        match self.vendor {
            GpuVendor::Nvidia => Some(false),
            // Intel's own place for it; an Arc card has another one.
            GpuVendor::Intel => Some(self.id == "0000:00:02.0"),
            // The third byte is the format, which is 1 for cards.
            GpuVendor::Amd => {
                let metrics = fs::read(self.device_path.as_ref()?.join("gpu_metrics")).ok()?;
                metrics.get(2).map(|format| *format > 1)
            }
            GpuVendor::Other => None,
        }
    }

    /// The memory a game can use, when the driver tells. Graphics in the
    /// processor take most of theirs from the system's.
    pub fn memory(&self) -> Option<u64> {
        let own = self.vram_total()?;
        Some(if self.integrated() == Some(true) {
            own + self.gtt_total().unwrap_or(0)
        } else {
            own
        })
    }

    /// The used and total memory of a card, also of an NVIDIA one, whose driver
    /// tells only its own tool. That takes a moment.
    pub fn memory_now(&self, tools: &Tools) -> Option<(u64, u64)> {
        if self.vendor != GpuVendor::Nvidia {
            return self.vram_used().zip(self.vram_total());
        }
        let output = std::process::Command::new(tools.find("nvidia-smi")?)
            .arg(format!("--id={}", self.id))
            .args([
                "--query-gpu=memory.used,memory.total",
                "--format=csv,noheader,nounits",
            ])
            .stdin(std::process::Stdio::null())
            .output()
            .ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        let (used, total) = text.trim().split_once(',')?;
        let bytes = |mebibytes: &str| Some(mebibytes.trim().parse::<u64>().ok()? << 20);
        Some((bytes(used)?, bytes(total)?))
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
        .or_else(|| listed_name(Path::new("/usr/share"), device, vendor))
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

/// The name on the box, from the lists that Mesa's driver library and the system
/// keep. The first one tells AMD cards with the same chip apart.
fn listed_name(share: &Path, device: &Path, vendor: GpuVendor) -> Option<String> {
    let id = |name: &str| {
        let text = fs::read_to_string(device.join(name)).ok()?;
        Some(text.trim().strip_prefix("0x")?.to_ascii_lowercase())
    };
    let (chip, maker) = (id("device")?, id("vendor")?);
    if vendor == GpuVendor::Amd
        && let Some(revision) = id("revision")
        && let Ok(list) = fs::read_to_string(share.join("libdrm/amdgpu.ids"))
    {
        let name = list.lines().find_map(|line| {
            let mut parts = line.splitn(3, ',').map(str::trim);
            (parts.next()?.eq_ignore_ascii_case(&chip)
                && parts.next()?.eq_ignore_ascii_case(&revision))
            .then(|| parts.next().map(str::to_owned))?
        });
        if name.is_some() {
            return name;
        }
    }
    let list = ["hwdata/pci.ids", "misc/pci.ids"]
        .iter()
        .find_map(|name| fs::read(share.join(name)).ok())?;
    let list = String::from_utf8_lossy(&list);
    let name = list
        .lines()
        .skip_while(|line| !line.starts_with(&format!("{maker}  ")))
        .skip(1)
        .take_while(|line| line.starts_with(['\t', '#']))
        .find_map(|line| line.strip_prefix(&format!("\t{chip}  ")))?;
    // "Navi 31 [Radeon RX 7900 XT]": the chip, and what it is sold as.
    let sold_as = name
        .split_once('[')
        .and_then(|(_, rest)| rest.split_once(']'));
    let name = sold_as.map_or(name, |(name, _)| name).trim();
    Some(format!("{} {name}", vendor.label()))
}

/// Selects a GPU by explicit preference, otherwise a card before graphics in the
/// processor, and then the one with the most known memory: only AMD's driver says
/// how much there is, so memory alone would put a small AMD chip before every
/// NVIDIA and Intel card. A preference that matches nothing returns `None` rather
/// than silently using a different GPU.
pub fn select<'a>(devices: &'a [GpuDevice], preference: Option<&str>) -> Option<&'a GpuDevice> {
    if let Some(preference) = preference {
        return devices.iter().find(|device| device.matches(preference));
    }
    devices.iter().max_by_key(|device| {
        (
            device.vendor != GpuVendor::Other,
            device.integrated() != Some(true),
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
    fn cards_have_the_name_they_are_sold_under() {
        let dir = tempfile::tempdir().unwrap();
        let (share, device) = (dir.path().join("share"), dir.path().join("device"));
        for folder in ["libdrm", "misc"] {
            fs::create_dir_all(share.join(folder)).unwrap();
        }
        fs::create_dir(&device).unwrap();
        let name = |vendor: (&str, GpuVendor), chip: &str, revision: &str| {
            fs::write(device.join("vendor"), format!("{}\n", vendor.0)).unwrap();
            fs::write(device.join("device"), format!("{chip}\n")).unwrap();
            fs::write(device.join("revision"), format!("{revision}\n")).unwrap();
            listed_name(&share, &device, vendor.1)
        };
        let amd = ("0x1002", GpuVendor::Amd);
        let intel = ("0x8086", GpuVendor::Intel);
        assert_eq!(name(amd, "0x744c", "0xc8"), None, "no lists");
        fs::write(
            share.join("libdrm/amdgpu.ids"),
            "# comment\n1.0.0\n744C,\tC8,\tAMD Radeon RX 7900 XTX\n744C,\tCC,\tAMD Radeon RX 7900 XT\n",
        )
        .unwrap();
        fs::write(
            share.join("misc/pci.ids"),
            b"# caf\xe9\n1002  AMD/ATI\n\t744c  Navi 31 [Radeon RX 7900 XT/XTX]\n\t\t1002 0e3b  Other\n8086  Intel\n\t0001  Plain chip\n\t56a0  DG2 [Arc A770]\n",
        )
        .unwrap();
        let known = |found: Option<String>| found.unwrap();
        assert_eq!(known(name(amd, "0x744c", "0xcc")), "AMD Radeon RX 7900 XT");
        assert_eq!(
            known(name(amd, "0x744c", "0xff")),
            "AMD Radeon RX 7900 XT/XTX"
        );
        assert_eq!(known(name(intel, "0x56a0", "0x08")), "Intel Arc A770");
        assert_eq!(known(name(intel, "0x0001", "0x00")), "Intel Plain chip");
        assert_eq!(name(amd, "0x56a0", "0x00"), None, "another maker's");
    }

    /// What the driver of one simulated card says: `amdgpu` its memory in MiB,
    /// the version of its graphics core and the format of its metrics.
    type Amd = (u64, Option<(u64, u64)>, u8);

    fn computer(cards: &[(&str, &str, &str, Option<Amd>)]) -> (tempfile::TempDir, Vec<GpuDevice>) {
        let root = tempfile::tempdir().unwrap();
        for (index, (vendor, slot, driver, amd)) in cards.iter().enumerate() {
            let node = format!("renderD{}", 128 + index);
            let memory = amd.map(|(mebibytes, ..)| (mebibytes << 20, 0));
            fake_gpu(root.path(), &node, vendor, slot, driver, memory);
            let device = root.path().join(&node).join("device");
            let Some((_, core, format)) = amd else {
                continue;
            };
            fs::write(device.join("gpu_metrics"), [120, 0, *format, 0]).unwrap();
            fs::write(device.join("mem_info_gtt_total"), (8u64 << 30).to_string()).unwrap();
            if let Some((major, minor)) = core {
                let core = device.join("ip_discovery/die/0/GC/0");
                fs::create_dir_all(&core).unwrap();
                fs::write(core.join("major"), format!("{major}\n")).unwrap();
                fs::write(core.join("minor"), format!("{minor}\n")).unwrap();
            }
        }
        let devices = enumerate_at(root.path());
        assert_eq!(devices.len(), cards.len());
        (root, devices)
    }

    /// Common computers, the card a game gets on each and the runtime that is
    /// suggested with the list the launcher is built with.
    #[test]
    fn common_computers_get_the_right_card_and_runtime() {
        const AMD: &str = "0x1002";
        const NVIDIA: &str = "0x10de";
        const INTEL: &str = "0x8086";
        let card = |mebibytes, core| (AMD, "0000:03:00.0", "amdgpu", Some((mebibytes, core, 1)));
        let chip = |core| (AMD, "0000:0f:00.0", "amdgpu", Some((512, core, 2)));
        let nvidia = (NVIDIA, "0000:01:00.0", "nvidia", None);
        let arc = (INTEL, "0000:03:00.0", "xe", None);
        let intel = (INTEL, "0000:00:02.0", "i915", None);
        let computers = [
            ("RX 5700", vec![card(8176, Some((10, 1)))], 0, "larpcity"),
            ("RX 6800", vec![card(16368, Some((10, 3)))], 0, "pengvin"),
            ("RX 7900", vec![card(24560, Some((11, 0)))], 0, "pengvin"),
            ("RX 9070", vec![card(16304, Some((12, 0)))], 0, "pengvin"),
            ("RX 580, old kernel", vec![card(8192, None)], 0, "larpcity"),
            ("Steam Deck", vec![chip(Some((10, 3)))], 0, "pengvin"),
            ("GeForce", vec![nvidia], 0, "larpcity"),
            (
                "GeForce, nouveau",
                vec![(NVIDIA, "0000:01:00.0", "nouveau", None)],
                0,
                "larpcity",
            ),
            ("Intel laptop", vec![intel], 0, "larpcity"),
            ("Arc", vec![arc], 0, "larpcity"),
            ("Intel and Arc", vec![intel, arc], 1, "larpcity"),
            ("Intel and GeForce", vec![intel, nvidia], 1, "larpcity"),
            (
                "Intel and Radeon",
                vec![intel, card(8176, Some((10, 3)))],
                1,
                "pengvin",
            ),
            // The chip in a Ryzen would do for PengVIn, but it is not the one
            // that a game gets.
            (
                "Ryzen and GeForce",
                vec![chip(Some((10, 3))), nvidia],
                1,
                "larpcity",
            ),
            (
                "Ryzen and Arc",
                vec![chip(Some((11, 5))), arc],
                1,
                "larpcity",
            ),
            (
                "Ryzen and Radeon",
                vec![chip(Some((10, 3))), card(24560, Some((11, 0)))],
                1,
                "pengvin",
            ),
            (
                "Ryzen and an old Radeon",
                vec![chip(Some((11, 0))), card(4096, None)],
                1,
                "larpcity",
            ),
        ];
        for (name, cards, expected, runtime) in computers {
            let (_root, devices) = computer(&cards);
            let gpu = select(&devices, None).unwrap();
            assert_eq!(gpu.id, cards[expected].1, "{name}");
            let (entry, _) = crate::runtime_list::recommended(
                crate::runtime_list::built_in().entries.iter(),
                Some(gpu.card()),
                |_| Some(true),
            )
            .unwrap();
            assert_eq!(entry.id, runtime, "{name}");
            assert!(
                entry
                    .needs
                    .unmet(Some(gpu.card()), |_| Some(true))
                    .is_empty(),
                "{name}"
            );
        }

        // Graphics in the processor use the system's memory as well.
        let (_root, devices) = computer(&[chip(Some((10, 3))), card(8176, Some((11, 0)))]);
        let memory: Vec<_> = devices.iter().map(|gpu| gpu.memory().unwrap()).collect();
        assert_eq!(memory, [8176 << 20, (512 << 20) + (8 << 30)]);
        // A card that sleeps does not give its metrics, which is no chip's habit.
        let (root, _) = computer(&[chip(Some((10, 3))), card(256, Some((11, 0)))]);
        fs::remove_file(root.path().join("renderD129/device/gpu_metrics")).unwrap();
        let devices = enumerate_at(root.path());
        assert_eq!(select(&devices, None).unwrap().id, "0000:03:00.0");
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
                "{} · {} · {:?} · driver={:?} · integrated={:?} vram={:?} used={:?} gtt={:?}",
                device.id,
                device.name,
                device.vendor,
                device.driver,
                device.integrated(),
                device.vram_total(),
                device.vram_used(),
                device.gtt_used()
            );
        }
        let selected = select(&devices, None).unwrap();
        println!("selected by default: {} ({})", selected.name, selected.id);
    }
}
