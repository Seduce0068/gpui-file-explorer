// SPDX-License-Identifier: AGPL-3.0-or-later
//! Volume/mount discovery for the sidebar.
//!
//! Linux-first and dependency-free: `/proc/mounts` is parsed from raw bytes
//! (preserving non-UTF-8 mount paths on Unix), pseudo filesystems and system
//! mounts are filtered out, and duplicate mount points are collapsed last-wins.
//! Other platforms return an empty list for now (documented in the README);
//! they can be added later without changing the UI.
//!
//! Windows drive discovery now lives in the `gfe-win32` crate: every `unsafe`
//! Win32 call (`GetLogicalDrives`, `GetVolumeInformationW`) is isolated there so
//! this crate keeps `#![forbid(unsafe_code)]`. The pure projection helpers below
//! remain as headless tests of the `MountPoint` shape that `gfe-win32` mirrors;
//! the real [`list_mounts`] only maps the returned `MountInfo`s into `MountPoint`s.
//!
//! This module is GPUI-free so the parser can be unit tested headlessly.

use std::path::PathBuf;

/// One mount point shown in the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountPoint {
    /// Device/source as reported by the kernel (e.g. `/dev/nvme0n1pX`).
    /// On Windows this holds `C:` plus the volume label, e.g. `C: (System)`.
    pub source: String,
    /// Directory where the filesystem is mounted.
    pub path: PathBuf,
    /// Filesystem type (e.g. `ext4`, `vfat`).
    pub fs_type: String,
}

/// Pure: expand a Win32 `GetLogicalDrives` bitmask into drive letters `A`..`Z`.
///
/// Bit *i* (0-based) corresponds to `b'A' + i`; the remaining bits of the
/// `u32` are ignored. Production Windows code now lives in `gfe-win32`; this
/// helper is kept as a headless regression test of the same drive-letter layout.
#[cfg(test)]
pub fn drive_letters_from_mask(mask: u32) -> Vec<char> {
    (0..26u32)
        .filter_map(|index| (mask & (1u32 << index) != 0).then_some(char::from(b'A' + index as u8)))
        .collect()
}

/// Pure: convert a drive mask and a per-letter volume-info lookup into sidebar
/// entries. `volume_for` receives the drive letter and returns
/// `(volume label, filesystem name)` as produced by `GetVolumeInformationW`.
///
/// The volume label is folded into `source` because the sidebar tooltip already
/// renders `path · fs_type · source`; this keeps the platform-neutral
/// `MountPoint` shape unchanged for the Linux parser. `gfe-win32`'s
/// `MountInfo` follows the same rules, so mapping it into `MountPoint` is a
/// field-for-field copy.
#[cfg(test)]
pub fn mount_points_from_drive_mask(
    mask: u32,
    mut volume_for: impl FnMut(char) -> (String, String),
) -> Vec<MountPoint> {
    drive_letters_from_mask(mask)
        .into_iter()
        .map(|letter| {
            let (label, fs_type) = volume_for(letter);
            let source = if label.is_empty() {
                format!("{}:", letter)
            } else {
                format!("{}: ({label})", letter)
            };
            MountPoint {
                source,
                path: PathBuf::from(format!("{}:\\", letter)),
                fs_type,
            }
        })
        .collect()
}

/// Filesystem types that are useful in a file-manager sidebar. Pseudo
/// filesystems (`proc`, `sysfs`, `tmpfs`, `overlay`, `squashfs`, ...) are
/// deliberately excluded.
#[cfg(any(target_os = "linux", test))]
const ALLOWED_FS: &[&str] = &[
    "ext2",
    "ext3",
    "ext4",
    "btrfs",
    "xfs",
    "f2fs",
    "bcachefs",
    "zfs",
    "vfat",
    "exfat",
    "ntfs",
    "ntfs3",
    "fuseblk",
    "nfs",
    "nfs4",
    "cifs",
    "smb3",
    "9p",
    "fuse.sshfs",
    "fuse.rclone",
    "fuse.smbnetfs",
];

#[cfg(any(target_os = "linux", test))]
fn fs_is_visible(fs_type: &str) -> bool {
    ALLOWED_FS.contains(&fs_type)
}

/// System mount points that would only add noise to the sidebar.
/// Operates on raw bytes so non-UTF-8 mount paths are checked without lossy
/// conversion.
#[cfg(any(target_os = "linux", test))]
fn path_is_visible_bytes(path: &[u8]) -> bool {
    if path == b"/" {
        return true;
    }
    const HIDDEN_PREFIXES: &[&[u8]] = &[
        b"/proc",
        b"/sys",
        b"/dev",
        b"/snap",
        b"/run/credentials",
        b"/var/lib/docker",
        b"/var/lib/containers",
    ];
    !HIDDEN_PREFIXES.iter().any(|prefix| {
        path == *prefix || (path.starts_with(prefix) && path.get(prefix.len()) == Some(&b'/'))
    })
}

#[cfg(test)]
fn path_is_visible(path: &str) -> bool {
    path_is_visible_bytes(path.as_bytes())
}

/// Decode the octal escapes used by `/proc/mounts` (`\040` = space,
/// `\011` = tab, `\012` = newline, `\134` = backslash) into raw bytes.
#[cfg(any(target_os = "linux", test))]
fn unescape_mount_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\' && index + 3 < bytes.len() {
            // Slice the byte buffer, not `&str`: the next three bytes may end
            // inside a multi-byte UTF-8 character (e.g. `\aい`), and slicing
            // `&str` at a non-char boundary would panic.
            let octal = &bytes[index + 1..index + 4];
            if octal.iter().all(|byte| (b'0'..=b'7').contains(byte)) {
                if let Ok(byte) = u8::from_str_radix(
                    std::str::from_utf8(octal).expect("octal digits are ASCII"),
                    8,
                ) {
                    out.push(byte);
                    index += 4;
                    continue;
                }
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    out
}

#[cfg(test)]
fn unescape_mount_field(value: &str) -> String {
    String::from_utf8_lossy(&unescape_mount_bytes(value.as_bytes())).into_owned()
}

/// Convert raw decoded mount path bytes into a `PathBuf`, preserving arbitrary
/// non-UTF-8 bytes on Unix via `OsString::from_vec`.
#[cfg(any(target_os = "linux", test))]
fn path_from_mount_bytes(bytes: Vec<u8>) -> PathBuf {
    #[cfg(unix)]
    {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        PathBuf::from(OsString::from_vec(bytes))
    }
    #[cfg(not(unix))]
    {
        PathBuf::from(String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// Parse raw `/proc/mounts` bytes into visible, last-wins de-duplicated,
/// sorted mounts.
#[cfg(any(target_os = "linux", test))]
pub fn parse_mounts_bytes(data: &[u8]) -> Vec<MountPoint> {
    let mut mounts: Vec<MountPoint> = Vec::new();
    for line in data.split(|byte| *byte == b'\n') {
        let mut fields = line
            .split(|byte| byte.is_ascii_whitespace())
            .filter(|field| !field.is_empty());
        let Some(source) = fields.next() else {
            continue;
        };
        let Some(raw_path) = fields.next() else {
            continue;
        };
        let Some(raw_fs_type) = fields.next() else {
            continue;
        };
        let Ok(fs_type) = std::str::from_utf8(raw_fs_type) else {
            continue;
        };
        let path_bytes = unescape_mount_bytes(raw_path);
        if !path_is_visible_bytes(&path_bytes) || !fs_is_visible(fs_type) {
            continue;
        }
        let mount = MountPoint {
            source: String::from_utf8_lossy(&unescape_mount_bytes(source)).into_owned(),
            path: path_from_mount_bytes(path_bytes),
            fs_type: fs_type.to_string(),
        };
        // Later entries in `/proc/mounts` shadow earlier mounts at the same
        // mount point, so keep the last visible entry (last-wins).
        if let Some(existing) = mounts
            .iter_mut()
            .find(|existing| existing.path == mount.path)
        {
            *existing = mount;
        } else {
            mounts.push(mount);
        }
    }
    mounts.sort_by(|left, right| left.path.cmp(&right.path));
    mounts
}

/// Parse `/proc/mounts` UTF-8 text into visible, last-wins de-duplicated,
/// sorted mounts.
#[cfg(any(target_os = "linux", test))]
#[cfg(test)]
pub fn parse_mounts(text: &str) -> Vec<MountPoint> {
    parse_mounts_bytes(text.as_bytes())
}

/// Upper bound on bytes read from `/proc/mounts` to prevent unbounded allocation.
#[cfg(any(target_os = "linux", test))]
const MAX_MOUNTS_BYTES: u64 = 4 * 1024 * 1024;

/// Read a mounts-style file as raw bytes up to `max_bytes`.
#[cfg(any(target_os = "linux", test))]
fn read_mounts_file_bounded(path: impl AsRef<std::path::Path>, max_bytes: u64) -> Vec<u8> {
    use std::io::Read;
    let Ok(file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let mut buf = Vec::new();
    let _ = file.take(max_bytes).read_to_end(&mut buf);
    buf
}

/// Read a mounts-style file as raw bytes.
///
/// Blocking: this touches the filesystem on the calling thread. UI code must
/// offload it (e.g. `cx.background_spawn(async { mounts::list_mounts() })`).
/// Using bounded raw reads instead of `read_to_string` avoids failing the entire
/// mount table if any mount point contains non-UTF-8 bytes and caps memory usage.
#[cfg(target_os = "linux")]
fn read_mounts_file(path: impl AsRef<std::path::Path>) -> Vec<u8> {
    read_mounts_file_bounded(path, MAX_MOUNTS_BYTES)
}

/// List the visible mounts on the current system. Blocking: call from the
/// background executor only — `/proc/mounts` is read on the calling thread.
#[cfg(target_os = "linux")]
pub fn list_mounts() -> Vec<MountPoint> {
    parse_mounts_bytes(&read_mounts_file("/proc/mounts"))
}

/// Windows: real drive-letter discovery through the `gfe-win32` FFI boundary.
///
/// All `unsafe` Win32 calls are confined to that crate (documented invariants:
/// NUL-terminated UTF-16 buffers, fixed WCHAR capacities, no HWND ownership).
/// Here we only convert its neutral `MountInfo` values into `MountPoint`s; the
/// field meanings (`source` = `C: (Label)`, `path` = `C:\`, `fs_type`) are the
/// same projection that the pure test helpers above exercise.
#[cfg(target_os = "windows")]
pub fn list_mounts() -> Vec<MountPoint> {
    gfe_win32::logical_drives()
        .into_iter()
        .map(|info| MountPoint {
            source: info.source,
            path: PathBuf::from(info.path),
            fs_type: info.fs_type,
        })
        .collect()
}

/// Other non-Linux/non-Windows platforms: no volume discovery yet (the sidebar
/// simply omits the "ドライブ" section).
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn list_mounts() -> Vec<MountPoint> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
/dev/nvme0n1pX / ext4 rw,relatime 0 0
proc /proc proc rw,nosuid,nodev,noexec,relatime 0 0
sysfs /sys sysfs rw,nosuid,nodev,noexec,relatime 0 0
tmpfs /run tmpfs rw,nosuid,nodev 0 0
/dev/nvme0n1p1 /boot/efi vfat rw,relatime,fmask=0077 0 0
/dev/sdX1 /media/testuser/USB\040Drive exfat rw,nosuid,nodev 0 0
/dev/nvme0n1pX /mnt/timeshift ext4 rw,relatime 0 0
/snap/core24/1643 /snap/core24/1643 squashfs ro,nodev 0 0
overlay /var/lib/docker/overlay2/abc overlay rw 0 0
/dev/nvme0n1pX /mnt/timeshift ext4 rw,relatime 0 0
/dev/sdc1 /snap/data ext4 rw,relatime 0 0
/dev/sdd1 /var/lib/docker/volumes ext4 rw,relatime 0 0
"#;
    // The last two lines use ALLOWED filesystems at hidden mount points, so
    // they pass `fs_is_visible` and can only be dropped by `path_is_visible`.
    // Without them, every hidden path in SAMPLE was also pseudo-fs and the
    // parser tests never exercised the path filter non-vacuously.

    #[test]
    fn filters_pseudo_filesystems_and_dedupes() {
        let mounts = parse_mounts(SAMPLE);
        let paths: Vec<String> = mounts
            .iter()
            .map(|mount| mount.path.display().to_string())
            .collect();
        assert_eq!(
            paths,
            vec![
                "/",
                "/boot/efi",
                "/media/testuser/USB Drive",
                "/mnt/timeshift"
            ]
        );
        assert_eq!(mounts[0].fs_type, "ext4");
        assert_eq!(mounts[2].fs_type, "exfat");
    }

    #[test]
    fn duplicate_mount_points_keep_last_entry() {
        let text = "\
/dev/sda1 /mnt/data ext4 rw,relatime 0 0
/dev/sdb1 /mnt/data btrfs rw,relatime 0 0
";
        let mounts = parse_mounts(text);
        assert_eq!(mounts.len(), 1);
        assert_eq!(mounts[0].path, PathBuf::from("/mnt/data"));
        assert_eq!(mounts[0].source, "/dev/sdb1");
        assert_eq!(mounts[0].fs_type, "btrfs");
    }

    #[cfg(unix)]
    #[test]
    fn parse_mounts_bytes_preserves_non_utf8_paths() {
        use std::os::unix::ffi::OsStrExt;

        let mut data = Vec::new();
        data.extend_from_slice(b"/dev/sda1 /mnt/raw-\xff-drive ext4 rw 0 0\n");
        data.extend_from_slice(br"/dev/sdb1 /mnt/octal-\377-drive xfs rw 0 0");
        data.push(b'\n');

        let mounts = parse_mounts_bytes(&data);
        assert_eq!(mounts.len(), 2);
        assert_eq!(
            mounts[0].path.as_os_str().as_bytes(),
            b"/mnt/octal-\xff-drive"
        );
        assert_eq!(
            mounts[1].path.as_os_str().as_bytes(),
            b"/mnt/raw-\xff-drive"
        );
    }

    #[test]
    fn path_is_visible_rejects_hidden_paths_even_with_allowed_filesystem() {
        // Positive control: ext4 is an ALLOWED filesystem, so the hidden paths
        // below are rejected by the path filter alone (not by fs filtering).
        assert!(fs_is_visible("ext4"));
        assert!(!path_is_visible("/snap/data"));
        assert!(!path_is_visible("/var/lib/docker/volumes"));

        // A mount table holding only allowed-fs mounts at hidden paths must
        // still parse to nothing, proving `parse_mounts` really consults the
        // path filter rather than getting the same result from `fs_is_visible`.
        let hidden_only = "/dev/sdc1 /snap/data ext4 rw 0 0\n\
                           /dev/sdd1 /var/lib/docker/volumes ext4 rw 0 0\n";
        assert!(parse_mounts(hidden_only).is_empty());
    }

    #[test]
    fn path_is_visible_uses_exact_hidden_prefixes_not_plain_string_prefixes() {
        assert!(path_is_visible("/"));
        assert!(!path_is_visible("/proc"));
        assert!(!path_is_visible("/proc/self"));
        // Boundary: "/procx" shares the prefix string but is not inside /proc.
        assert!(path_is_visible("/procx"));
        assert!(path_is_visible("/procfs/mounts"));
        // The same component-aware rule applies to the longer hidden prefix.
        assert!(!path_is_visible("/var/lib/docker"));
        assert!(path_is_visible("/var/lib/dockerized"));
    }

    #[test]
    fn unescapes_octal_fields() {
        assert_eq!(
            unescape_mount_field(r"/media/USB\040Drive"),
            "/media/USB Drive"
        );
        assert_eq!(unescape_mount_field(r"a\011b"), "a\tb");
        assert_eq!(unescape_mount_field(r"a\134b"), r"a\b");
        assert_eq!(unescape_mount_field("plain"), "plain");

        // Non-octal digits after a backslash: keep the escape verbatim.
        assert_eq!(unescape_mount_field(r"a\xyzb"), r"a\xyzb");
        // \777 = 511 does not fit in a byte: keep the escape verbatim.
        assert_eq!(unescape_mount_field(r"a\777b"), r"a\777b");
        // Fewer than three digits before the end: keep the escape verbatim.
        assert_eq!(unescape_mount_field(r"a\04"), r"a\04");
        assert_eq!(unescape_mount_field(r"a\0"), r"a\0");
        // A backslash followed by bytes that end inside a multi-byte UTF-8
        // character must not panic (the octal slice is taken from raw bytes).
        assert_eq!(unescape_mount_field("\\aい"), "\\aい");
        assert_eq!(unescape_mount_field("い\\a"), "い\\a");
    }

    #[test]
    fn unescape_preserves_utf8_and_octal_utf8() {
        assert_eq!(unescape_mount_field("/mnt/日本語"), "/mnt/日本語");
        // \303\251 is the UTF-8 byte sequence for 'é'.
        assert_eq!(unescape_mount_field(r"/mnt/caf\303\251"), "/mnt/café");
    }

    #[test]
    fn skips_malformed_lines() {
        let mounts = parse_mounts("garbage\n/dev/sda1\n/dev/sda1 /data ext4 rw 0 0\n");
        assert_eq!(mounts.len(), 1);
        assert_eq!(mounts[0].path, PathBuf::from("/data"));
    }

    #[test]
    fn non_linux_returns_empty() {
        if cfg!(not(any(target_os = "linux", target_os = "windows"))) {
            assert!(list_mounts().is_empty());
        }
    }

    #[test]
    fn drive_letters_from_mask_maps_bits_to_letters() {
        // Bit i maps to 'A' + i; bit 26 is outside the A:..Z: range.
        assert_eq!(drive_letters_from_mask(0b0000_0101), vec!['A', 'C']);
        assert_eq!(drive_letters_from_mask(1 << 25), vec!['Z']);
        assert!(drive_letters_from_mask(1 << 26).is_empty());
        assert_eq!(drive_letters_from_mask((1 << 2) | 1), vec!['A', 'C']);
        assert!(drive_letters_from_mask(0).is_empty());
    }

    #[test]
    fn mount_points_from_drive_mask_builds_windows_roots_and_labels() {
        let mask = (1 << 0) | (1 << 2) | (1 << 25);
        let mounts = mount_points_from_drive_mask(mask, |letter| match letter {
            'C' => ("System".to_string(), "NTFS".to_string()),
            'Z' => (String::new(), "exFAT".to_string()),
            _ => (String::new(), String::new()),
        });
        assert_eq!(
            mounts
                .iter()
                .map(|mount| mount.path.display().to_string())
                .collect::<Vec<_>>(),
            vec![r"A:\", r"C:\", r"Z:\"]
        );
        assert_eq!(mounts[0].source, "A:");
        assert_eq!(mounts[1].source, "C: (System)");
        assert_eq!(mounts[1].fs_type, "NTFS");
        assert_eq!(mounts[2].source, "Z:");
        assert_eq!(mounts[2].fs_type, "exFAT");
    }

    #[test]
    fn empty_drive_mask_yields_no_mounts() {
        assert!(mount_points_from_drive_mask(0, |_| (String::new(), String::new())).is_empty());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn read_mounts_file_feeds_the_parser() {
        // The offloaded `list_mounts()` is read-then-parse; prove the two steps
        // still compose on a fixture (including non-UTF-8 bytes) instead of
        // relying on the host mount table.
        use std::os::unix::ffi::OsStrExt;
        use std::time::{SystemTime, UNIX_EPOCH};

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("gpui-fe-mounts-{}-{stamp}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("mounts");
        let mut fixture = SAMPLE.as_bytes().to_vec();
        fixture.extend_from_slice(b"/dev/sde1 /mnt/non-utf8-\xff ext4 rw 0 0\n");
        std::fs::write(&file, &fixture).unwrap();

        let mounts = parse_mounts_bytes(&read_mounts_file(&file));
        let non_utf8 = mounts
            .iter()
            .find(|mount| mount.source == "/dev/sde1")
            .expect("non-UTF-8 mount point must not fail the whole mounts read");
        assert_eq!(non_utf8.path.as_os_str().as_bytes(), b"/mnt/non-utf8-\xff");

        let utf8_paths: Vec<String> = mounts
            .iter()
            .filter(|mount| mount.source != "/dev/sde1")
            .map(|mount| mount.path.display().to_string())
            .collect();
        assert_eq!(
            utf8_paths,
            vec![
                "/",
                "/boot/efi",
                "/media/testuser/USB Drive",
                "/mnt/timeshift"
            ]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_mounts_file_bounded_caps_allocation() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("gpui-fe-mounts-cap-{}-{stamp}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("mounts");
        std::fs::write(&file, vec![b'a'; 1024]).unwrap();

        let read = read_mounts_file_bounded(&file, 128);
        assert_eq!(read.len(), 128);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
