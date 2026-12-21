#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::process::Command;

#[cfg(any(target_os = "windows", target_os = "macos"))]
use super::Gpu;
use super::HardwareProfile;

#[cfg(any(target_os = "windows", target_os = "macos"))]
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

#[cfg(target_os = "ios")]
pub(super) fn populate(profile: &mut HardwareProfile) {
    use std::{ffi::CStr, mem, ptr};

    unsafe extern "C" {
        fn os_proc_available_memory() -> usize;
    }

    fn sysctl_u64(name: &CStr) -> Option<u64> {
        let mut value = 0u64;
        let mut length = mem::size_of::<u64>();

        let status = unsafe {
            libc::sysctlbyname(
                name.as_ptr(),
                ptr::from_mut(&mut value).cast(),
                &mut length,
                ptr::null_mut(),
                0,
            )
        };

        (status == 0 && length == mem::size_of::<u64>()).then_some(value)
    }

    fn sysctl_string(name: &CStr) -> Option<String> {
        let mut length = 0usize;

        let probe = unsafe {
            libc::sysctlbyname(
                name.as_ptr(),
                ptr::null_mut(),
                &mut length,
                ptr::null_mut(),
                0,
            )
        };

        if probe != 0 || length == 0 {
            return None;
        }

        let mut buffer = vec![0u8; length];

        let status = unsafe {
            libc::sysctlbyname(
                name.as_ptr(),
                buffer.as_mut_ptr().cast(),
                &mut length,
                ptr::null_mut(),
                0,
            )
        };

        if status != 0 || length == 0 {
            return None;
        }

        buffer.truncate(length);

        let text = CStr::from_bytes_until_nul(&buffer)
            .ok()?
            .to_str()
            .ok()?
            .trim();

        (!text.is_empty()).then(|| text.to_owned())
    }

    if let Some(machine) = sysctl_string(c"hw.machine") {
        profile.cpu = machine;
    }

    if let Some(total) = sysctl_u64(c"hw.memsize") {
        profile.memory_total = total;
    }

    let available = unsafe { os_proc_available_memory() } as u64;

    profile.memory_available = if available > 0 {
        available
    } else {
        profile.memory_total
    };
}
