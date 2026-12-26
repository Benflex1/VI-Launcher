//! Hardware-aware graphics recommendation.
//!
//! The launcher only recommends; it never claims a mode is validated when the
//! descriptor lacks the data to say so. When VRAM or vendor requirements are
//! known, modes that do not fit are skipped and the reason is reported. When
//! the host GPU is unknown, its driver does not say how much memory it has or the
//! descriptor declares no requirements, the runtime's own Recommended preset is
//! used and called that.

use crate::adapters::{Adapter, Mode};
use crate::gpu::{GpuDevice, GpuVendor};
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Recommendation {
    pub mode_id: String,
    pub preset: String,
    /// True only when host hardware facts actually influenced the choice.
    pub hardware_aware: bool,
    pub reason: String,
}

const fn vendor_id(vendor: GpuVendor) -> Option<&'static str> {
    match vendor {
        GpuVendor::Amd => Some("amd"),
        GpuVendor::Nvidia => Some("nvidia"),
        GpuVendor::Intel => Some("intel"),
        GpuVendor::Other => None,
    }
}

const GIB: u64 = 1024 * 1024 * 1024;

/// Whether `mode` is for this card. `None` when it wants an amount of memory and
/// the driver does not say how much there is.
fn mode_fits(mode: &Mode, gpu: &GpuDevice) -> Option<bool> {
    if !mode.vendors.is_empty()
        && let Some(id) = vendor_id(gpu.vendor)
        && !mode.vendors.iter().any(|v| v.eq_ignore_ascii_case(id))
    {
        return Some(false);
    }
    let Some(needed) = mode.min_vram_gb else {
        return Some(true);
    };
    // Drivers report a little less than what is on the box.
    Some(gpu.memory()?.div_ceil(GIB) >= u64::from(needed))
}

fn rank(mode: &Mode) -> (u32, u32) {
    let width = mode
        .output
        .split('x')
        .find_map(|part| part.parse::<u32>().ok())
        .unwrap_or(0);
    (mode.quality_rank.unwrap_or(0), width)
}

/// Recommends a mode for the adapter and host GPU. `presets` maps preset names
/// to mode IDs exactly as declared in the manifest.
pub fn recommend(adapter: &Adapter, gpu: Option<&GpuDevice>) -> Recommendation {
    let recommended_mode = adapter
        .presets
        .get("Recommended")
        .cloned()
        .or_else(|| adapter.modes.first().map(|m| m.id.clone()))
        .unwrap_or_default();

    let own_choice = |because: String| Recommendation {
        mode_id: recommended_mode.clone(),
        preset: "Recommended".into(),
        hardware_aware: false,
        reason: format!("The runtime's own choice. {because}"),
    };
    let Some(gpu) = gpu else {
        return own_choice("Your graphics card was not recognised.".into());
    };
    let declares_requirements = adapter
        .modes
        .iter()
        .any(|mode| mode.min_vram_gb.is_some() || !mode.vendors.is_empty());
    if !declares_requirements {
        return own_choice("It does not say what it needs of a graphics card.".into());
    }

    // The runtime's Recommended mode comes first when it is for this card.
    let preferred = adapter
        .modes
        .iter()
        .find(|mode| mode.id == recommended_mode);
    match preferred.map(|mode| (mode, mode_fits(mode, gpu))) {
        Some((mode, Some(true))) => {
            return Recommendation {
                mode_id: mode.id.clone(),
                preset: "Recommended".into(),
                hardware_aware: true,
                reason: match gpu.memory() {
                    Some(bytes) => format!(
                        "It fits your {} with {} GiB of graphics memory.",
                        gpu.name,
                        bytes.div_ceil(GIB)
                    ),
                    None => format!("It is made for {} graphics cards.", gpu.vendor.label()),
                },
            };
        }
        Some((mode, None)) => {
            return own_choice(format!(
                "It needs about {} GiB of graphics memory, and your driver does not say how much your {} has.",
                mode.min_vram_gb.unwrap_or_default(),
                gpu.name
            ));
        }
        _ => {}
    }

    // Otherwise the highest-ranked mode that is known to fit.
    let best = adapter
        .modes
        .iter()
        .filter(|mode| mode_fits(mode, gpu) == Some(true))
        .max_by_key(|mode| rank(mode));
    if let Some(best) = best {
        return Recommendation {
            mode_id: best.id.clone(),
            preset: "Balanced".into(),
            hardware_aware: true,
            reason: format!(
                "The runtime's own choice needs more than your {}. This is the best one that fits.",
                gpu.name
            ),
        };
    }

    // Nothing is known to fit: the runtime's own choice, said honestly.
    Recommendation {
        hardware_aware: true,
        ..own_choice(format!(
            "Nothing it offers is known to fit your {}, so it may not run well.",
            gpu.name
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::Adapter;

    fn adapter() -> Adapter {
        let mut a = crate::adapters::roster(false).remove(0);
        a.modes = vec![
            Mode {
                id: "ultra".into(),
                output: "2560x1440".into(),
                internal: String::new(),
                upscaler: String::new(),
                quality: String::new(),
                frame_generation: String::new(),
                min_vram_gb: Some(24),
                vendors: vec!["amd".into()],
                quality_rank: Some(30),
            },
            Mode {
                id: "high".into(),
                output: "1920x1080".into(),
                internal: String::new(),
                upscaler: String::new(),
                quality: String::new(),
                frame_generation: String::new(),
                min_vram_gb: Some(8),
                vendors: vec![],
                quality_rank: Some(20),
            },
        ];
        a.presets = [("Recommended".to_owned(), "ultra".to_owned())]
            .into_iter()
            .collect();
        a
    }

    fn gpu(vendor: GpuVendor, vram_gb: u64) -> GpuDevice {
        GpuDevice {
            id: "test".into(),
            name: "Test GPU".into(),
            vendor,
            driver: None,
            render_node: None,
            device_path: None,
            vram_bytes: Some(vram_gb * 1024 * 1024 * 1024),
        }
    }

    #[test]
    fn unknown_gpu_uses_runtime_default_without_claiming_awareness() {
        let a = adapter();
        let rec = recommend(&a, None);
        assert!(!rec.hardware_aware);
        assert_eq!(rec.mode_id, "ultra");
    }

    #[test]
    fn insufficient_vram_downgrades_to_a_fitting_mode() {
        let a = adapter();
        let rec = recommend(&a, Some(&gpu(GpuVendor::Amd, 12)));
        assert!(rec.hardware_aware);
        assert_eq!(rec.mode_id, "high");
        assert!(rec.reason.contains("best one that fits"));
    }

    #[test]
    fn vendor_mismatch_is_reported_but_other_modes_remain() {
        let a = adapter();
        // NVIDIA 24 GiB: ultra is AMD-only, so high is chosen.
        let rec = recommend(&a, Some(&gpu(GpuVendor::Nvidia, 24)));
        assert_eq!(rec.mode_id, "high");
        assert!(rec.hardware_aware);
    }

    #[test]
    fn fitting_recommended_mode_is_hardware_justified() {
        let a = adapter();
        let rec = recommend(&a, Some(&gpu(GpuVendor::Amd, 24)));
        assert_eq!(rec.mode_id, "ultra");
        assert_eq!(
            rec.reason,
            "It fits your Test GPU with 24 GiB of graphics memory."
        );
    }

    #[test]
    fn descriptor_without_requirements_is_labelled_default() {
        let mut a = adapter();
        for mode in &mut a.modes {
            mode.min_vram_gb = None;
            mode.vendors.clear();
        }
        let rec = recommend(&a, Some(&gpu(GpuVendor::Amd, 24)));
        assert!(!rec.hardware_aware);
        assert!(rec.reason.contains("does not say what it needs"));
    }

    #[test]
    fn unknown_memory_never_counts_as_enough() {
        let mut a = adapter();
        a.modes[0].vendors.clear();
        let mut card = gpu(GpuVendor::Nvidia, 0);
        card.vram_bytes = None;
        let rec = recommend(&a, Some(&card));
        assert!(!rec.hardware_aware);
        assert_eq!(rec.mode_id, "ultra");
        assert!(rec.reason.contains("needs about 24 GiB"), "{}", rec.reason);
        assert!(rec.reason.contains("does not say"), "{}", rec.reason);
        // A card that is short of a few megabytes has what is on its box.
        card.vram_bytes = Some((24 << 30) - (100 << 20));
        assert!(recommend(&a, Some(&card)).reason.starts_with("It fits"));
        // A mode for another maker's cards does not fit, whatever the memory.
        a.modes[0].vendors = vec!["amd".into()];
        card.vram_bytes = None;
        let rec = recommend(&a, Some(&card));
        assert_eq!(rec.mode_id, "ultra");
        assert!(rec.reason.contains("may not run well"), "{}", rec.reason);
    }
}
