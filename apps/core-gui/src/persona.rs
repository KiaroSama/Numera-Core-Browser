//! Per-OS persona fingerprint profiles shared by launcher arguments and the Tauri v2 frontend.

use core_identity::DevicePresetId;

use crate::state::OsFamilyFilter;

#[derive(Debug, Clone)]
pub(crate) struct PersonaProfile {
    pub chromium_ua: String,
    pub firefox_ua: String,
    pub firefox_oscpu: String,
    pub ua_platform: &'static str,
    pub ua_platform_version: &'static str,
    pub ua_architecture: &'static str,
    pub ua_bitness: &'static str,
    pub ua_wow64: bool,
    pub navigator_vendor: &'static str,
    pub hardware_concurrency: u32,
    pub device_memory_gb: u32,
    pub webgl_vendor: &'static str,
    pub webgl_renderer: &'static str,
    pub webgpu_vendor: &'static str,
    pub webgpu_architecture: &'static str,
    pub webgpu_description: &'static str,
    pub system_ui_font: &'static str,
    pub font_allowlist: &'static str,
    pub speech_voices: &'static str,
    pub color_gamut: &'static str,
    pub dynamic_range: &'static str,
    pub webauthn_uvpaa: bool,
}

pub(crate) fn persona_profile(
    os: OsFamilyFilter,
    preset_id: &DevicePresetId,
    engine_version: &str,
) -> PersonaProfile {
    let major = engine_version.split('.').next().unwrap_or("159");
    match os {
        OsFamilyFilter::Windows => PersonaProfile {
            chromium_ua: format!(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{engine_version} Safari/537.36"
            ),
            firefox_ua: format!(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:{major}.0) Gecko/20100101 Firefox/{major}.0"
            ),
            firefox_oscpu: "Windows NT 10.0; Win64; x64".into(),
            ua_platform: "Windows",
            ua_platform_version: "15.0.0",
            ua_architecture: "x86",
            ua_bitness: "64",
            ua_wow64: false,
            navigator_vendor: "Google Inc.",
            hardware_concurrency: 8,
            device_memory_gb: 8,
            webgl_vendor: "Google Inc. (NVIDIA)",
            webgl_renderer: "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Direct3D11 vs_5_0 ps_5_0, D3D11)",
            webgpu_vendor: "nvidia",
            webgpu_architecture: "ampere",
            webgpu_description: "NVIDIA GeForce RTX 3060",
            system_ui_font: "Segoe UI",
            font_allowlist: "Segoe UI,Arial,Calibri,Consolas,Georgia,Tahoma,Times New Roman,Verdana",
            speech_voices: "Microsoft David,Microsoft Zira,Microsoft Mark",
            color_gamut: "srgb",
            dynamic_range: "standard",
            webauthn_uvpaa: true,
        },
        OsFamilyFilter::Macos => PersonaProfile {
            chromium_ua: format!(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{engine_version} Safari/537.36"
            ),
            firefox_ua: format!(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:{major}.0) Gecko/20100101 Firefox/{major}.0"
            ),
            firefox_oscpu: "Intel Mac OS X 10.15".into(),
            ua_platform: "macOS",
            ua_platform_version: "15.4.1",
            ua_architecture: "arm",
            ua_bitness: "64",
            ua_wow64: false,
            navigator_vendor: "Apple Computer, Inc.",
            hardware_concurrency: 8,
            device_memory_gb: 8,
            webgl_vendor: "Google Inc. (Apple)",
            webgl_renderer: "ANGLE (Apple, ANGLE Metal Renderer: Apple M3, Unspecified Version)",
            webgpu_vendor: "apple",
            webgpu_architecture: "metal-3",
            webgpu_description: "Apple M3",
            system_ui_font: "-apple-system",
            font_allowlist: "San Francisco,SF Pro Display,Helvetica Neue,Helvetica,Arial,Menlo,Monaco,Courier New,Apple Color Emoji",
            speech_voices: "Samantha,Alex,Victoria,Daniel",
            color_gamut: "p3",
            dynamic_range: "high",
            webauthn_uvpaa: true,
        },
        OsFamilyFilter::Linux => PersonaProfile {
            chromium_ua: format!(
                "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{engine_version} Safari/537.36"
            ),
            firefox_ua: format!(
                "Mozilla/5.0 (X11; Linux x86_64; rv:{major}.0) Gecko/20100101 Firefox/{major}.0"
            ),
            firefox_oscpu: "Linux x86_64".into(),
            ua_platform: "Linux",
            ua_platform_version: "6.8.0",
            ua_architecture: "x86",
            ua_bitness: "64",
            ua_wow64: false,
            navigator_vendor: "Google Inc.",
            hardware_concurrency: 8,
            device_memory_gb: 8,
            webgl_vendor: "Google Inc. (Intel)",
            webgl_renderer: "ANGLE (Intel, Mesa Intel(R) Iris(R) Xe Graphics (ADL GT2), OpenGL 4.6)",
            webgpu_vendor: "intel",
            webgpu_architecture: "gen-12lp",
            webgpu_description: "Intel Iris Xe Graphics",
            system_ui_font: "Ubuntu",
            font_allowlist: "Ubuntu,Cantarell,DejaVu Sans,Liberation Sans,Noto Sans,Noto Color Emoji",
            speech_voices: "English (America),English (Great Britain)",
            color_gamut: "srgb",
            dynamic_range: "standard",
            webauthn_uvpaa: false,
        },
        OsFamilyFilter::Android => {
            let model = if preset_id.as_str().contains("s24") {
                "SM-S921B"
            } else {
                "Pixel 9"
            };
            PersonaProfile {
                chromium_ua: format!(
                    "Mozilla/5.0 (Linux; Android 15; {model}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{engine_version} Mobile Safari/537.36"
                ),
                firefox_ua: format!(
                    "Mozilla/5.0 (Android 15; Mobile; rv:{major}.0) Gecko/{major}.0 Firefox/{major}.0"
                ),
                firefox_oscpu: "Linux armv81".into(),
                ua_platform: "Android",
                ua_platform_version: "15.0.0",
                ua_architecture: "arm",
                ua_bitness: "64",
                ua_wow64: false,
                navigator_vendor: "Google Inc.",
                hardware_concurrency: 8,
                device_memory_gb: 8,
                webgl_vendor: "Google Inc. (Qualcomm)",
                webgl_renderer: "ANGLE (Qualcomm, Adreno (TM) 750, OpenGL ES 3.2)",
                webgpu_vendor: "qualcomm",
                webgpu_architecture: "adreno-7xx",
                webgpu_description: "Qualcomm Adreno 750",
                system_ui_font: "Roboto",
                font_allowlist: "Roboto,Droid Sans,Noto Sans,Noto Color Emoji",
                speech_voices: "English (United States),English (United Kingdom)",
                color_gamut: "p3",
                dynamic_range: "high",
                webauthn_uvpaa: true,
            }
        }
        OsFamilyFilter::Ios => {
            let gpu_desc = if preset_id.as_str().contains("15") {
                "Apple A16 GPU"
            } else {
                "Apple A18 Pro GPU"
            };
            PersonaProfile {
                chromium_ua: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_4 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.4 Mobile/15E148 Safari/604.1".into(),
                firefox_ua: format!(
                    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_4 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) FxiOS/{major}.0 Mobile/15E148 Safari/605.1.15"
                ),
                firefox_oscpu: "iPhone OS 18_4".into(),
                ua_platform: "iOS",
                ua_platform_version: "18.4.0",
                ua_architecture: "arm",
                ua_bitness: "64",
                ua_wow64: false,
                navigator_vendor: "Apple Computer, Inc.",
                hardware_concurrency: 6,
                device_memory_gb: 8,
                webgl_vendor: "Apple Inc.",
                webgl_renderer: "Apple GPU",
                webgpu_vendor: "apple",
                webgpu_architecture: "metal-3",
                webgpu_description: gpu_desc,
                system_ui_font: "-apple-system",
                font_allowlist: "SF Pro Text,SF Pro Display,Helvetica Neue,Helvetica,Arial,Apple Color Emoji",
                speech_voices: "Samantha,Daniel,Karen",
                color_gamut: "p3",
                dynamic_range: "high",
                webauthn_uvpaa: true,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persona_profiles_cover_all_os_and_variants() -> Result<(), core_contracts::CoreError> {
        let cases = [
            (
                OsFamilyFilter::Windows,
                "desktop-windows-1080p",
                "Google Inc.",
            ),
            (
                OsFamilyFilter::Macos,
                "desktop-macos-1440p",
                "Apple Computer, Inc.",
            ),
            (OsFamilyFilter::Linux, "desktop-linux-1080p", "Google Inc."),
            (OsFamilyFilter::Android, "android-pixel-9", "Google Inc."),
            (OsFamilyFilter::Android, "android-s24", "Google Inc."),
            (
                OsFamilyFilter::Ios,
                "iphone-16-pro-sim",
                "Apple Computer, Inc.",
            ),
            (OsFamilyFilter::Ios, "iphone-15-sim", "Apple Computer, Inc."),
        ];
        for (os, preset, vendor) in cases {
            let id = DevicePresetId::parse(preset)?;
            let p = persona_profile(os, &id, "159.0.8154.34");
            assert_eq!(p.navigator_vendor, vendor);
            assert!(!p.chromium_ua.is_empty());
            assert!(!p.firefox_ua.is_empty());
            assert!(!p.webgl_renderer.is_empty());
        }
        Ok(())
    }
}
