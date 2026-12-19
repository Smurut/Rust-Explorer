//! Drive capacity overview. Uses the OS volume APIs (through `sysinfo`'s disk module),
//! so it never walks the filesystem.

use std::path::PathBuf;

use sysinfo::Disks;

#[derive(Clone, Debug)]
pub struct DriveInfo {
    pub mount: PathBuf,
    /// Short label such as "C:" (or the mount point on other platforms).
    pub letter: String,
    /// Volume label, e.g. "Windows" or "Data". May be empty.
    pub label: String,
    pub file_system: String,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
}

impl DriveInfo {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.free)
    }

    /// Fraction of the drive in use, 0.0..=1.0.
    pub fn used_fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.used() as f64 / self.total as f64).clamp(0.0, 1.0) as f32
        }
    }

    pub fn display_name(&self) -> String {
        if self.label.is_empty() {
            format!("Local Disk ({})", self.letter)
        } else {
            format!("{} ({})", self.label, self.letter)
        }
    }
}

/// Queries all mounted volumes. Cheap (one OS call per volume) but still run on a
/// background thread because optical/network drives can stall.
pub fn query_drives() -> Vec<DriveInfo> {
    // An error here means the OS refused to enumerate volumes; show an empty list then.
    let Ok(disks) = Disks::new_with_refreshed_list() else {
        return Vec::new();
    };
    let mut drives: Vec<DriveInfo> = disks
        .iter()
        .filter(|disk| disk.total_space() > 0)
        .filter(|disk| {
            // Off Windows (dev builds), hide pseudo filesystems so the list stays meaningful.
            let fs = disk.file_system().to_string_lossy().to_lowercase();
            cfg!(windows)
                || !matches!(
                    fs.as_str(),
                    "tmpfs" | "devtmpfs" | "overlay" | "squashfs" | "proc" | "sysfs"
                )
        })
        .map(|disk| {
            let mount = disk.mount_point().to_path_buf();
            let letter = mount
                .to_string_lossy()
                .trim_end_matches(['\\', '/'])
                .to_owned();
            DriveInfo {
                letter: if letter.is_empty() {
                    "/".to_owned()
                } else {
                    letter
                },
                mount,
                label: disk.name().to_string_lossy().into_owned(),
                file_system: disk.file_system().to_string_lossy().into_owned(),
                total: disk.total_space(),
                free: disk.available_space(),
                removable: disk.is_removable(),
            }
        })
        .collect();
    drives.sort_by(|a, b| a.mount.cmp(&b.mount));
    drives.dedup_by(|a, b| a.mount == b.mount);
    drives
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_math() {
        let d = DriveInfo {
            mount: "C:\\".into(),
            letter: "C:".into(),
            label: String::new(),
            file_system: "NTFS".into(),
            total: 1000,
            free: 250,
            removable: false,
        };
        assert_eq!(d.used(), 750);
        assert!((d.used_fraction() - 0.75).abs() < 1e-6);
        assert_eq!(d.display_name(), "Local Disk (C:)");
    }

    #[test]
    fn free_larger_than_total_does_not_underflow() {
        let d = DriveInfo {
            mount: "X:\\".into(),
            letter: "X:".into(),
            label: "Odd".into(),
            file_system: "FAT".into(),
            total: 10,
            free: 99,
            removable: true,
        };
        assert_eq!(d.used(), 0);
        assert_eq!(d.used_fraction(), 0.0);
    }

    #[test]
    fn querying_does_not_panic() {
        let _ = query_drives();
    }
}
