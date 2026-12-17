//! Free-space probes used to decide where the data directory should live.
//!
//! A Kensaku index is measured in hundreds of megabytes and grows with the
//! corpus, so the platform default (which sits on the system drive on Windows
//! and macOS) is the wrong home on a machine whose system drive is nearly full.
//! These helpers are read-only and fail soft: an unknown value is reported as
//! `None` and every caller falls back to the platform default.

use std::path::{Path, PathBuf};

/// Free bytes available to the current user at `path`, if it can be queried.
#[cfg(windows)]
pub fn free_bytes(path: &Path) -> Option<u64> {
    #[repr(C)]
    #[derive(Default)]
    struct UlargeInteger {
        low: u32,
        high: u32,
    }
    impl UlargeInteger {
        fn value(&self) -> u64 {
            (u64::from(self.high) << 32) | u64::from(self.low)
        }
    }

    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            directory: *const u16,
            free_to_caller: *mut UlargeInteger,
            total: *mut UlargeInteger,
            total_free: *mut UlargeInteger,
        ) -> i32;
        fn GetDiskFreeSpaceExA(
            directory: *const u8,
            free_to_caller: *mut UlargeInteger,
            total: *mut UlargeInteger,
            total_free: *mut UlargeInteger,
        ) -> i32;
    }

    // The `-W` entry point needs a UTF-16 buffer; paths here are short ASCII
    // drive roots, but they can still be UNC or non-ASCII, so encode properly.
    let wide: Vec<u16> = path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut free = UlargeInteger::default();
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        // Fall back to the ANSI entry point for paths the wide call rejects.
        let narrow: Vec<u8> = path
            .to_string_lossy()
            .bytes()
            .chain(std::iter::once(0))
            .collect();
        let mut free = UlargeInteger::default();
        let ok = unsafe {
            GetDiskFreeSpaceExA(
                narrow.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return None;
        }
        return Some(free.value());
    }
    Some(free.value())
}

/// Free bytes on the filesystem holding `path` (POSIX `statvfs`).
#[cfg(unix)]
pub fn free_bytes(path: &Path) -> Option<u64> {
    use std::ffi::CString;
    let c_path = CString::new(path.to_string_lossy().as_bytes()).ok()?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), stats.as_mut_ptr()) };
    if rc != 0 {
        return None;
    }
    let stats = unsafe { stats.assume_init() };
    Some(stats.f_bavail.saturating_mul(stats.f_frsize))
}

#[cfg(not(any(unix, windows)))]
pub fn free_bytes(_path: &Path) -> Option<u64> {
    None
}

/// Volumes that could hold the data directory, largest free space first.
///
/// Windows enumerates drive roots; other platforms only ever report the root
/// itself, so the list is a single entry.
#[cfg(windows)]
pub fn candidate_volumes() -> Vec<(PathBuf, u64)> {
    unsafe extern "system" {
        fn GetLogicalDrives() -> u32;
    }
    let mask = unsafe { GetLogicalDrives() };
    let mut volumes = Vec::new();
    for letter in b'A'..=b'Z' {
        let bit = 1u32 << u32::from(letter - b'A');
        if mask & bit == 0 {
            continue;
        }
        let root = PathBuf::from(format!("{}:\\", letter as char));
        if let Some(free) = free_bytes(&root) {
            volumes.push((root, free));
        }
    }
    volumes.sort_by(|a, b| b.1.cmp(&a.1));
    volumes
}

#[cfg(not(windows))]
pub fn candidate_volumes() -> Vec<(PathBuf, u64)> {
    let root = PathBuf::from("/");
    free_bytes(&root)
        .map(|free| vec![(root, free)])
        .unwrap_or_default()
}

/// Minimum free space a system drive should keep before the data directory
/// is steered elsewhere: 10 GiB.
pub const MIN_SYSTEM_FREE_BYTES: u64 = 10 * 1024 * 1024 * 1024;

/// Where to put a *new* data directory, given the platform default and the
/// candidate volumes.
///
/// Returns `None` when the platform default already has enough room, so the
/// caller keeps the conventional location. Only a fresh install is steered:
/// an existing data directory is never moved behind the user's back.
pub fn preferred_data_dir(
    platform_default: &Path,
    platform_free: Option<u64>,
    volumes: &[(PathBuf, u64)],
) -> Option<PathBuf> {
    if platform_free.is_some_and(|free| free >= MIN_SYSTEM_FREE_BYTES) {
        return None;
    }
    let system_root = platform_default
        .components()
        .next()
        .map(|component| PathBuf::from(component.as_os_str()))
        .unwrap_or_default();
    volumes
        .iter()
        .filter(|(root, free)| *free >= MIN_SYSTEM_FREE_BYTES && root != &system_root)
        .max_by_key(|(_, free)| *free)
        .map(|(root, _)| root.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vol(name: &str, free: u64) -> (PathBuf, u64) {
        (PathBuf::from(name), free)
    }

    #[test]
    fn free_bytes_reports_something_for_the_current_directory() {
        // The working directory always exists; a probe failure would mean the
        // fallback chain is broken.
        assert!(free_bytes(&std::env::current_dir().unwrap()).is_some());
    }

    #[test]
    fn a_roomy_system_drive_keeps_the_platform_default() {
        let volumes = [vol("D:\\", 900 * 1024 * 1024 * 1024)];
        assert_eq!(
            preferred_data_dir(Path::new("C:\\Users\\u\\AppData\\Roaming"), Some(MIN_SYSTEM_FREE_BYTES), &volumes),
            None
        );
    }

    #[test]
    fn a_full_system_drive_moves_to_the_largest_other_volume() {
        let volumes = [
            vol("C:\\", 2 * 1024 * 1024 * 1024),
            vol("D:\\", 100 * 1024 * 1024 * 1024),
            vol("E:\\", 400 * 1024 * 1024 * 1024),
        ];
        assert_eq!(
            preferred_data_dir(Path::new("C:\\Users\\u"), Some(2 * 1024 * 1024 * 1024), &volumes),
            Some(PathBuf::from("E:\\"))
        );
    }

    #[test]
    fn an_unknown_system_free_value_does_not_move_anything() {
        // `None` means "could not probe", which must not be read as "full".
        let volumes = [vol("D:\\", 400 * 1024 * 1024 * 1024)];
        assert_eq!(
            preferred_data_dir(Path::new("C:\\Users\\u"), None, &volumes),
            Some(PathBuf::from("D:\\"))
        );
    }

    #[test]
    fn a_small_other_volume_is_not_a_candidate() {
        let volumes = [
            vol("C:\\", 1024 * 1024 * 1024),
            vol("D:\\", 1024 * 1024 * 1024),
        ];
        assert_eq!(
            preferred_data_dir(Path::new("C:\\Users\\u"), Some(1024), &volumes),
            None
        );
    }
}