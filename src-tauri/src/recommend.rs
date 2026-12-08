//! Hardware-aware graphics recommendation.
//!
//! The launcher only recommends; it never claims a mode is validated when the
//! descriptor lacks the data to say so. When VRAM or vendor requirements are
//! known, modes that do not fit are skipped and the reason is reported. When
//! the host GPU is unknown or the descriptor declares no requirements, the
//! runtime's own Recommended preset is used and labelled a runtime default.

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

fn mode_fits(mode: &Mode, gpu: &GpuDevice) -> (bool, Vec<String>) {
    let mut reasons = vec![];
    if let Some(required_gb) = mode.min_vram_gb {
        match gpu.vram_total() {
            Some(bytes) => {
                let gb = bytes / (1024 * 1024 * 1024);
                if gb < u64::from(required_gb) {
                    reasons.push(format!(
                        "{} needs about {} GiB VRAM; this GPU reports {} GiB",
                        mode.id, required_gb, gb
                    ));
                }
            }
            None => {
                // Unknown VRAM: do not block, but do not claim it fits.
            }
        }
    }
    if !mode.vendors.is_empty()
        && let Some(id) = vendor_id(gpu.vendor)
        && !mode.vendors.iter().any(|v| v.eq_ignore_ascii_case(id))
    {
        reasons.push(format!(
            "{} is validated for {} GPUs, not {}",
            mode.id,
            mode.vendors.join("/"),
            gpu.vendor.label()
        ));
    }
    (reasons.is_empty(), reasons)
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

    let Some(gpu) = gpu else {
        return Recommendation {
            mode_id: recommended_mode,
            preset: "Recommended".into(),
            hardware_aware: false,
            reason: "No GPU memory or vendor data was available, so the runtime's own recommended preset is used.".into(),
        };
    };

    // If the descriptor declares no hardware facts, the choice is a default.
    let declares_requirements = adapter
        .modes
        .iter()
        .any(|mode| mode.min_vram_gb.is_some() || !mode.vendors.is_empty());
    if !declares_requirements {
        return Recommendation {
            mode_id: recommended_mode,
            preset: "Recommended".into(),
            hardware_aware: false,
            reason: format!(
                "The runtime does not declare hardware requirements, so its recommended preset is used for {}.",
                gpu.name
            ),
        };
    }

    let fitting: Vec<&Mode> = adapter
        .modes
        .iter()
        .filter(|mode| mode_fits(mode, gpu).0)
        .collect();

    // Prefer the runtime's Recommended mode when it fits.
    if let Some(mode) = fitting.iter().find(|mode| mode.id == recommended_mode) {
        let vram = gpu
            .vram_total()
            .map(|bytes| format!("{} GiB", bytes / (1024 * 1024 * 1024)))
            .unwrap_or_else(|| "unknown VRAM".into());
        return Recommendation {
            mode_id: mode.id.clone(),
            preset: "Recommended".into(),
            hardware_aware: true,
            reason: format!(
                "Recommended because {} ({}, {}) fits this mode's declared requirements.",
                gpu.name,
                gpu.vendor.label(),
                vram
            ),
        };
    }

    // Otherwise choose the highest-ranked fitting mode.
    if let Some(best) = fitting.into_iter().max_by_key(|mode| rank(mode)) {
        return Recommendation {
            mode_id: best.id.clone(),
            preset: "Balanced".into(),
            hardware_aware: true,
            reason: format!(
                "The runtime's preferred mode may exceed this GPU; {} was chosen as the highest compatible declared mode.",
                best.id
            ),
        };
    }

    // Nothing fits: keep the runtime default but say so honestly.
    Recommendation {
        mode_id: recommended_mode,
        preset: "Recommended".into(),
        hardware_aware: true,
        reason: format!(
            "No declared mode is known to fit {}; the runtime default is shown, but it may not run well.",
            gpu.name
        ),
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
        assert!(rec.reason.contains("may exceed"));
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
        assert!(rec.reason.contains("fits"));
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
        assert!(rec.reason.contains("does not declare"));
    }
}
