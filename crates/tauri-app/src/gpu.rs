//! GPU 检测模块（v0.6）。
//!
//! 跨平台检测 NVIDIA / Apple Metal / Vulkan 设备，给推理端选最合适的 backend。
//! 优先级：CUDA > Metal > Vulkan > CPU。

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct GpuInfo {
    pub vendor: GpuVendor,
    pub name: String,
    pub driver_version: String,
    pub api: GpuApi,
    pub vram_mb: u64,
}

impl Default for GpuInfo {
    fn default() -> Self {
        Self {
            vendor: GpuVendor::Cpu,
            name: "CPU".into(),
            driver_version: "n/a".into(),
            api: GpuApi::Cpu,
            vram_mb: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Apple,
    Qualcomm,
    Unknown,
    Cpu,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GpuApi {
    Cuda,
    Metal,
    Vulkan,
    Rocm,
    OpenCl,
    Cpu,
}

/// 主入口：在启动时调一次，结果给 `lib.rs` log 一下并暴露给前端。
pub fn detect() -> GpuInfo {
    if let Some(info) = detect_nvidia() {
        return info;
    }
    if let Some(info) = detect_apple_metal() {
        return info;
    }
    if let Some(info) = detect_vulkan() {
        return info;
    }
    GpuInfo::default()
}

// ---------- 实现 ----------

#[cfg(target_os = "windows")]
fn detect_nvidia() -> Option<GpuInfo> {
    // Windows: nvidia-smi 一定在 PATH（用户装了 NVIDIA driver）
    use std::process::Command;
    let out = Command::new("nvidia-smi")
        .args(["--query-gpu=name,driver_version,memory.total", "--format=csv,noheader"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().next()?;
    let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
    if parts.len() < 3 {
        return None;
    }
    let vram_mb = parse_vram(parts[2]).unwrap_or(0);
    Some(GpuInfo {
        vendor: GpuVendor::Nvidia,
        name: parts[0].to_string(),
        driver_version: parts[1].to_string(),
        api: GpuApi::Cuda,
        vram_mb,
    })
}

#[cfg(target_os = "linux")]
fn detect_nvidia() -> Option<GpuInfo> {
    use std::process::Command;
    let out = Command::new("nvidia-smi")
        .args(["--query-gpu=name,driver_version,memory.total", "--format=csv,noheader"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().next()?;
    let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
    if parts.len() < 3 {
        return None;
    }
    let vram_mb = parse_vram(parts[2]).unwrap_or(0);
    Some(GpuInfo {
        vendor: GpuVendor::Nvidia,
        name: parts[0].to_string(),
        driver_version: parts[1].to_string(),
        api: GpuApi::Cuda,
        vram_mb,
    })
}

#[cfg(target_os = "macos")]
fn detect_nvidia() -> Option<GpuInfo> {
    // Apple Silicon / Intel Mac：依赖 Metal
    detect_apple_metal()
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
fn detect_nvidia() -> Option<GpuInfo> {
    None
}

#[cfg(target_os = "macos")]
fn detect_apple_metal() -> Option<GpuInfo> {
    use std::process::Command;
    let out = Command::new("system_profiler")
        .args(["SPDisplaysDataType", "-detailLevel", "basic"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    // 找 "Chipset Model:" 后的行
    let mut name = String::new();
    for line in text.lines() {
        if line.contains("Chipset Model:") {
            name = line
                .split(':')
                .nth(1)
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            break;
        }
    }
    if name.is_empty() {
        return None;
    }
    let vendor = if name.contains("Apple") {
        GpuVendor::Apple
    } else {
        GpuVendor::Unknown
    };
    Some(GpuInfo {
        vendor,
        name,
        driver_version: "Metal".into(),
        api: GpuApi::Metal,
        vram_mb: 0, // 统一内存无法直接读
    })
}

#[cfg(not(target_os = "macos"))]
fn detect_apple_metal() -> Option<GpuInfo> {
    None
}

fn detect_vulkan() -> Option<GpuInfo> {
    use std::process::Command;
    // 优先 vulkaninfo（Vulkan SDK 自带）；失败则尝试 nvidia-smi（fallback NVIDIA）
    if let Ok(out) = Command::new("vulkaninfo").args(["--summary"]).output() {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut name = String::new();
            let mut driver = String::new();
            let mut api_version = String::new();
            for line in text.lines() {
                let t = line.trim();
                if t.starts_with("deviceName") {
                    name = t.split('=').nth(1).map(|s| s.trim().to_string()).unwrap_or_default();
                } else if t.starts_with("driverVersion") {
                    driver = t.split('=').nth(1).map(|s| s.trim().to_string()).unwrap_or_default();
                } else if t.starts_with("apiVersion") {
                    api_version = t.split('=').nth(1).map(|s| s.trim().to_string()).unwrap_or_default();
                }
            }
            if !name.is_empty() {
                return Some(GpuInfo {
                    vendor: GpuVendor::Unknown,
                    name,
                    driver_version: format!("{} (api {})", driver, api_version),
                    api: GpuApi::Vulkan,
                    vram_mb: 0,
                });
            }
        }
    }
    None
}

fn parse_vram(s: &str) -> Option<u64> {
    // "8192 MiB" / "8 GB" / "8192"
    let s = s.trim();
    if let Some(mib) = s.split_whitespace().next() {
        if let Ok(n) = mib.parse::<u64>() {
            return Some(n);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_cpu() {
        let g = GpuInfo::default();
        assert_eq!(g.vendor, GpuVendor::Cpu);
        assert_eq!(g.api, GpuApi::Cpu);
    }

    #[test]
    fn vram_parsing() {
        assert_eq!(parse_vram("8192 MiB"), Some(8192));
        assert_eq!(parse_vram("12288"), Some(12288));
    }
}
