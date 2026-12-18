use std::{
    fs,
    path::{Path, PathBuf},
};

use super::{Gpu, HardwareProfile};

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn field<'a>(input: &'a str, name: &str) -> Option<&'a str> {
    input
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find_map(|(key, value)| (key.trim() == name).then_some(value.trim()))
}

fn memory(input: &str, name: &str) -> u64 {
    field(input, name)
        .and_then(|value| {
            value
                .strip_suffix(" kB")?
                .parse::<u64>()
                .ok()?
                .checked_mul(1024)
        })
        .unwrap_or_default()
}

fn entries(path: PathBuf) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();

    paths.sort();
    paths
}

pub(super) fn populate(profile: &mut HardwareProfile, root: &Path) {
    let cpu = read(root.join("proc/cpuinfo"));
    let ram = read(root.join("proc/meminfo"));

    if let Some(name) = field(&cpu, "model name").or_else(|| field(&cpu, "Hardware")) {
        profile.cpu = name.to_owned();
    }

    profile.memory_total = memory(&ram, "MemTotal");
    profile.memory_available = memory(&ram, "MemAvailable");

    let mut nvidia = entries(root.join("proc/driver/nvidia/gpus"))
        .into_iter()
        .filter_map(|path| {
            let info = read(path.join("information"));

            Some(Gpu {
                name: field(&info, "Model")?.to_owned(),
                memory: None,
            })
        });

    for card in entries(root.join("sys/class/drm")) {
        if card
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix("card")?.parse::<u32>().ok())
            .is_none()
        {
            continue;
        }

        let device = card.join("device");
        let vendor = read(device.join("vendor"));
        let product = read(device.join("product_name"));

        let name = match vendor.as_str() {
            "0x10de" => nvidia
                .next()
                .map(|gpu| gpu.name)
                .unwrap_or_else(|| "NVIDIA".into()),
            "0x1002" => "AMD".into(),
            "0x8086" => "Intel".into(),
            "" if product.is_empty() => continue,
            _ => vendor,
        };
        let memory = read(device.join("mem_info_vram_total")).parse().ok();

        profile.gpus.push(Gpu {
            name: if product.is_empty() { name } else { product },
            memory,
        });
    }

    profile.gpus.extend(nvidia);
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::{Gpu, HardwareProfile, populate};

    #[test]
    fn parses_memory_and_distinct_cards_ignoring_connectors_and_render_nodes() {
        let root = tempdir().unwrap();

        for (path, value) in [
            ("proc/cpuinfo", "processor : 0\nmodel name  : Fixture CPU"),
            ("proc/meminfo", "MemTotal:  16384 kB\nMemAvailable: 8192 kB"),
            ("sys/class/drm/card0/device/vendor", "0x1002\n"),
            (
                "sys/class/drm/card0/device/mem_info_vram_total",
                "4294967296\n",
            ),
            ("sys/class/drm/card0-DP-1/device/vendor", "0x1002"),
            ("sys/class/drm/renderD128/device/vendor", "0x1002"),
            ("sys/class/drm/card1/device/vendor", "0x10de"),
            (
                "proc/driver/nvidia/gpus/0000:01:00.0/information",
                "Model:  NVIDIA Test\n",
            ),
            (
                "proc/driver/nvidia/gpus/0000:02:00.0/information",
                "Model: NVIDIA Second\n",
            ),
        ] {
            let file = root.path().join(path);

            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, value).unwrap();
        }

        let mut profile = HardwareProfile::default();

        populate(&mut profile, root.path());

        assert_eq!(profile.cpu, "Fixture CPU");
        assert_eq!(profile.memory_total, 16 * 1024 * 1024);
        assert_eq!(profile.memory_available, 8 * 1024 * 1024);
        assert_eq!(
            profile.gpus,
            [
                Gpu {
                    name: "AMD".into(),
                    memory: Some(4294967296)
                },
                Gpu {
                    name: "NVIDIA Test".into(),
                    memory: None
                },
                Gpu {
                    name: "NVIDIA Second".into(),
                    memory: None
                },
            ]
        );
    }
}
