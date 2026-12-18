use std::process::Command;

use super::{Gpu, HardwareProfile};

fn output(program: &str, arguments: &[&str]) -> String {
    Command::new(program)
        .args(arguments)
        .output()
        .ok()
        .filter(|result| result.status.success())
        .map(|result| String::from_utf8_lossy(&result.stdout).trim().to_owned())
        .unwrap_or_default()
}

#[cfg(target_os = "windows")]
pub(super) fn populate(profile: &mut HardwareProfile) {
    let report = output(
        "powershell.exe",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            r#"
        (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
        $system = Get-CimInstance Win32_OperatingSystem
        $system.TotalVisibleMemorySize * 1024
        $system.FreePhysicalMemory * 1024
        Get-CimInstance Win32_VideoController | ForEach-Object { "$($_.Name)|$($_.AdapterRAM)" }
        "#,
        ],
    );
    let mut lines = report.lines();

    if let Some(cpu) = lines.next() {
        profile.cpu = cpu.trim().to_owned();
    }

    profile.memory_total = lines
        .next()
        .and_then(|line| line.parse().ok())
        .unwrap_or_default();
    profile.memory_available = lines
        .next()
        .and_then(|line| line.parse().ok())
        .unwrap_or_default();
    profile.gpus = lines
        .filter_map(|line| {
            let (name, bytes) = line.split_once('|')?;

            Some(Gpu {
                name: name.to_owned(),
                memory: bytes.parse().ok(),
            })
        })
        .collect();
}

#[cfg(target_os = "macos")]
pub(super) fn populate(profile: &mut HardwareProfile) {
    let sysctl = |key| output("/usr/sbin/sysctl", &["-n", key]);
    let cpu = sysctl("machdep.cpu.brand_string");
    let page_size = sysctl("hw.pagesize").parse::<u64>().unwrap_or_default();
    let vm = output("/usr/bin/vm_stat", &[]);
    let displays = output("/usr/sbin/system_profiler", &["SPDisplaysDataType"]);

    if !cpu.is_empty() {
        profile.cpu = cpu;
    }

    profile.memory_total = sysctl("hw.memsize").parse().unwrap_or_default();
    profile.memory_available = vm
        .lines()
        .filter_map(|line| {
            let (kind, pages) = line.split_once(':')?;

            matches!(kind, "Pages free" | "Pages inactive" | "Pages speculative")
                .then(|| pages.trim().trim_end_matches('.').parse::<u64>().ok())?
        })
        .sum::<u64>()
        * page_size;

    for line in displays.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix("Chipset Model: ") {
            profile.gpus.push(Gpu {
                name: name.to_owned(),
                memory: None,
            });
        } else if line.starts_with("VRAM")
            && let Some(gpu) = profile.gpus.last_mut()
            && let Some((_, size)) = line.split_once(": ")
            && let Some((value, unit)) = size.split_once(' ')
        {
            gpu.memory = value.parse::<u64>().ok().and_then(|amount| match unit {
                "MB" => Some(amount << 20),
                "GB" => Some(amount << 30),
                _ => None,
            });
        }
    }
}
