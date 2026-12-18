use crate::catalog::ModelSpec;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gpu {
    pub name: String,
    pub memory: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HardwareProfile {
    pub cpu: String,
    pub threads: u32,
    pub memory_total: u64,
    pub memory_available: u64,
    pub disk_free: u64,
    pub gpus: Vec<Gpu>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fit {
    Comfortable,
    Workable,
    Slow,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequirementKind {
    Memory,
    Threads,
    GpuMemory,
    Disk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequirementCheck {
    pub kind: RequirementKind,
    pub minimum: u64,
    pub recommended: u64,
    pub available: u64,
}

impl RequirementCheck {
    pub fn fit(&self) -> Fit {
        if self.available >= self.recommended {
            Fit::Comfortable
        } else if self.available >= self.minimum {
            Fit::Workable
        } else if self.kind == RequirementKind::GpuMemory {
            Fit::Slow
        } else {
            Fit::Unsupported
        }
    }
}

pub fn assess(spec: &ModelSpec, hardware: &HardwareProfile) -> (Fit, Vec<RequirementCheck>) {
    let needs = spec.requirements;
    let gpu_memory = hardware
        .gpus
        .iter()
        .filter_map(|gpu| gpu.memory)
        .max()
        .unwrap_or_default();

    let mut checks = vec![
        RequirementCheck {
            kind: RequirementKind::Memory,
            minimum: needs.memory_minimum,
            recommended: needs.memory_recommended,
            available: hardware.memory_total,
        },
        RequirementCheck {
            kind: RequirementKind::Threads,
            minimum: u64::from(needs.threads_minimum),
            recommended: u64::from(needs.threads_recommended),
            available: u64::from(hardware.threads),
        },
        RequirementCheck {
            kind: RequirementKind::Disk,
            minimum: needs.disk,
            recommended: needs.disk,
            available: hardware.disk_free,
        },
    ];

    if let Some(recommended) = needs.gpu_memory_recommended {
        checks.push(RequirementCheck {
            kind: RequirementKind::GpuMemory,
            minimum: recommended,
            recommended,
            available: gpu_memory,
        });
    }

    let fit = checks
        .iter()
        .map(RequirementCheck::fit)
        .max()
        .unwrap_or(Fit::Comfortable);

    (fit, checks)
}
