//! Builds a community runtime from its source instead of downloading the
//! project's release package. The program and its shaders come from the
//! project's own `linux/build.sh`; the few third-party files a package needs
//! come from their publishers, checked against digests written here.

// The build steps that read every field arrive over the next commits.
#![allow(dead_code)]

/// A third-party file of a package, from its publisher.
#[derive(Debug)]
pub struct Pin {
    /// Where it goes, relative to the package (`app/`).
    pub path: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

/// How a runtime's source becomes its package.
#[derive(Debug)]
pub struct Recipe {
    /// The Linux package is built from the `release/linux-<tag>` branch the
    /// release notes name, not from the release tag (LarpCity).
    pub branch: bool,
    /// The built program: from the checkout, to the package.
    pub exe: (&'static str, &'static str),
    /// Single files from the checkout, to the package.
    pub copies: &'static [(&'static str, &'static str)],
    /// Folders from the checkout, to the package.
    pub dirs: &'static [(&'static str, &'static str)],
    pub pins: &'static [Pin],
}

/// VODKA's portable package, as its `linux/package.py` lists it.
pub const VODKA: Recipe = Recipe {
    branch: false,
    exe: (
        "target/x86_64-pc-windows-msvc/release/vodka.exe",
        "vodka.exe",
    ),
    copies: &[
        ("LICENSE", "LICENSE"),
        ("README.md", "README.md"),
        ("CHANGELOG.md", "CHANGELOG.md"),
        (
            "licenses/D3D12MA-LICENSE.txt",
            "licenses/D3D12MA-LICENSE.txt",
        ),
        (
            "licenses/D3D12MA-NOTICES.txt",
            "licenses/D3D12MA-NOTICES.txt",
        ),
        (
            "licenses/VI-Ultrawide-CREDITS.txt",
            "licenses/VI-Ultrawide-CREDITS.txt",
        ),
        ("linux/common.sh", "linux/common.sh"),
        ("linux/run.sh", "linux/run.sh"),
        ("linux/setup.sh", "linux/setup.sh"),
        ("linux/README.md", "linux/README.md"),
    ],
    dirs: &[("target/shader-replace", "shader-replace")],
    pins: &[],
};

macro_rules! dlss {
    ($file:literal) => {
        concat!(
            "https://raw.githubusercontent.com/NVIDIA/DLSS/v310.9.16/lib/Windows_x86_64/rel/",
            $file
        )
    };
}

macro_rules! fsr {
    ($file:literal) => {
        concat!(
            "https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/v2.4.0/Kits/FidelityFX/signedbin/",
            $file
        )
    };
}

/// LarpCity's Linux package. DLSS 310.9.16 and FidelityFX SDK 2.4.0 are the
/// versions its v1.3.1 package ships, byte for byte.
pub const LARPCITY: Recipe = Recipe {
    branch: true,
    exe: (
        "target/x86_64-pc-windows-msvc/release/larp.exe",
        "bin/larp.exe",
    ),
    copies: &[
        ("LICENSE", "LICENSE"),
        ("README.md", "README.md"),
        ("docs/linux.md", "docs/linux.md"),
    ],
    dirs: &[
        ("target/shader-replace", "bin/shader-replace"),
        ("linux", "linux"),
    ],
    pins: &[
        Pin {
            path: "bin/dlss/nvngx_dlss.dll",
            url: dlss!("nvngx_dlss.dll"),
            sha256: "d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e",
            size: 58_956_912,
        },
        Pin {
            path: "bin/dlss/nvngx_dlssd.dll",
            url: dlss!("nvngx_dlssd.dll"),
            sha256: "b49435ae346f227feafe7bbe937d88277ea0ee7323975ec06488f377fdb46cee",
            size: 48_343_664,
        },
        Pin {
            path: "bin/dlss/nvngx_dlssg.dll",
            url: dlss!("nvngx_dlssg.dll"),
            sha256: "8d59d49b36410dd6b62fef2503a5871d347415bd85d943fa0848563a95dd50c7",
            size: 7_506_544,
        },
        Pin {
            path: "bin/fsr/amd_fidelityfx_loader_dx12.dll",
            url: fsr!("amd_fidelityfx_loader_dx12.dll"),
            sha256: "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb",
            size: 39_184,
        },
        Pin {
            path: "bin/fsr/amd_fidelityfx_upscaler_dx12.dll",
            url: fsr!("amd_fidelityfx_upscaler_dx12.dll"),
            sha256: "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace",
            size: 57_664_272,
        },
        Pin {
            path: "bin/fsr/amd_fidelityfx_framegeneration_dx12.dll",
            url: fsr!("amd_fidelityfx_framegeneration_dx12.dll"),
            sha256: "e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6",
            size: 29_679_376,
        },
    ],
};
