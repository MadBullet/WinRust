//! System Restore integration and backup sessions.
//!
//! Two independent safety layers are offered to the user before any WinRust
//! component replaces a system binary:
//!
//! 1. **System Restore point** — `SRSetRestorePointW` with
//!    `MODIFY_SETTINGS`.  This is the same mechanism Control Panel → System
//!    Protection uses, so the snapshot can be rolled back from Windows itself
//!    even if WinRust is uninstalled.
//! 2. **Backup session** — the exact binaries about to be replaced are copied
//!    into `%PROGRAMDATA%\WinRust\backup\<timestamp>\` together with a
//!    small JSON manifest; tweaks that change the machine without replacing
//!    files (telemetry) capture registry values and service start types the
//!    same way, so a restore needs nothing but `copy` and `set`.
//!
//! Both are optional and independent: a machine may have System Restore
//! disabled by policy (common on corporate images), in which case the
//! backup session still protects the user.

use crate::error::{Result, WinError};
use crate::registry::{self, Root};
use crate::service::{ScManager, StartType, ACCESS_CHANGE_CONFIG};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::Restore::{
    SRSetRestorePointW, MODIFY_SETTINGS, RESTOREPOINTINFOW, STATEMGRSTATUS,
};

/// Description limit enforced by the API (`MAX_DESC_W`); longer strings are
/// silently truncated by Windows, so we truncate explicitly and keep it valid.
const MAX_DESC_W: usize = 256;

/// Outcome of a restore-point request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestorePointResult {
    pub created: bool,
    pub sequence: i64,
    /// Human-readable reason when creation failed (policy disabled, no admin,
    /// System Protection off, ...).
    pub message: String,
}

/// Create a manual restore point ("Checkpoint") with the given description.
///
/// Requires an elevated process; on a non-elevated call Windows returns
/// `ERROR_ACCESS_DENIED` (5) and we surface that verbatim in `message` so the
/// UI can tell the user to relaunch as administrator.
pub fn create_restore_point(description: &str) -> RestorePointResult {
    let mut desc: Vec<u16> = description.encode_utf16().take(MAX_DESC_W - 1).collect();
    desc.push(0);
    let mut info: RESTOREPOINTINFOW = unsafe { std::mem::zeroed() };
    info.dwEventType = windows_sys::Win32::System::Restore::BEGIN_SYSTEM_CHANGE;
    info.dwRestorePtType = MODIFY_SETTINGS;
    info.llSequenceNumber = 0;
    // `RESTOREPOINTINFOW` is `#[repr(packed)]` (`DWORD`-aligned), so the array
    // -- like every field of every Win32 packed struct below -- has to be
    // written through raw pointers: creating a `&mut [u16]` into a misaligned
    // field would be undefined behaviour (rustc's E0793).
    let len = desc.len().min(MAX_DESC_W);
    unsafe {
        let dst = std::ptr::addr_of_mut!(info.szDescription).cast::<u16>();
        std::ptr::copy_nonoverlapping(desc.as_ptr(), dst, len);
    }

    let mut status: STATEMGRSTATUS = unsafe { std::mem::zeroed() };
    let ok = unsafe { SRSetRestorePointW(&info, &mut status) };
    // Read packed fields into locals before formatting them.
    let (seq, state) = unsafe {
        (
            std::ptr::addr_of!(status.llSequenceNumber).read_unaligned(),
            std::ptr::addr_of!(status.nStatus).read_unaligned(),
        )
    };
    if ok == 0 {
        let code = state;
        return RestorePointResult {
            created: false,
            sequence: seq,
            message: if code == 0 {
                "System Restore refused the request (System Protection may be disabled)".to_string()
            } else {
                format!(
                    "System Restore error {}: {}",
                    code,
                    crate::format_error(code)
                )
            },
        };
    }
    RestorePointResult {
        created: true,
        sequence: seq,
        message: format!("Restore point #{seq} created"),
    }
}

/// Whether System Restore is enabled for the system drive, as configured in
/// `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore`.
///
/// This is informational only: the authoritative answer comes from the API
/// call itself, which is why [`create_restore_point`] is always attempted.
pub fn restore_enabled_hint() -> bool {
    let disabled = super::registry::read_machine_u32(
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore",
        "DisableSR",
    )
    .unwrap_or(0);
    disabled == 0
}

/// Is the current process elevated?  Restore points and system-binary replacement
/// both require it, so the UI uses this to gate the install buttons.
pub fn is_elevated() -> bool {
    crate::user::current_user().elevated
}

// ---------------------------------------------------------------------------
// Backup sessions
// ---------------------------------------------------------------------------

/// One file captured in a backup session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupEntry {
    /// Where the file was at backup time (absolute path).
    pub original: PathBuf,
    /// File name inside the backup directory.
    pub stored_as: String,
    pub existed: bool,
    pub size: u64,
}

/// A single registry value captured before a change.
///
/// The bytes are stored verbatim (type + payload) so a rollback re-creates the
/// value exactly as the machine had it, including values that are not plain
/// `REG_SZ`/`REG_DWORD`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistrySnapshot {
    /// "HKLM" or "HKCU".
    pub root: String,
    /// Key path relative to the root.
    pub path: String,
    /// Value name; `None` is the default value.
    pub name: Option<String>,
    /// The value before the change; `None` when the value did not exist.
    pub previous: Option<RegistryValue>,
}

/// The raw payload of one registry value.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistryValue {
    /// The registry type (`REG_DWORD`, `REG_SZ`, ...).
    pub ty: u32,
    /// The raw payload, exactly as the registry held it.
    pub data: Vec<u8>,
}

/// One service start-type captured before a change.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceSnapshot {
    /// Service name, e.g. "DiagTrack".
    pub name: String,
    /// Previous start type as the raw `SERVICE_*` number; `None` when the
    /// service did not exist.
    pub previous_start_type: Option<u32>,
    /// Whether the service was delayed-auto-start at capture time.
    pub previous_delayed: bool,
}

/// A completed backup session, persisted next to the copied files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupSession {
    pub created_unix: u64,
    pub label: String,
    pub restore_sequence: Option<i64>,
    pub entries: Vec<BackupEntry>,
    /// Registry values captured before a tweak.  Old manifests have no such
    /// field and load with an empty list, which is correct: they never
    /// captured registry state.
    #[serde(default)]
    pub registry: Vec<RegistrySnapshot>,
    /// Services whose start type was captured, same rule.
    #[serde(default)]
    pub services: Vec<ServiceSnapshot>,
}

impl BackupSession {
    pub fn directory(&self) -> PathBuf {
        backup_root().join(format!("{}", self.created_unix))
    }
}

/// Root of all WinRust backups: `%PROGRAMDATA%\WinRust\backup`.
pub fn backup_root() -> PathBuf {
    let base = std::env::var_os("PROGRAMDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    base.join("WinRust").join("backup")
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Copy every `path` that exists into a fresh timestamped backup directory and
/// write `session.json`.  Missing files are recorded with `existed: false` so a
/// rollback knows to delete a file that WinRust created from scratch.
pub fn backup_files(
    paths: &[PathBuf],
    label: &str,
    restore_sequence: Option<i64>,
) -> Result<BackupSession> {
    let created = now_unix();
    let dir = backup_root().join(created.to_string());
    std::fs::create_dir_all(&dir)
        .map_err(|e| WinError::Other(format!("create backup dir: {e}")))?;

    let mut entries = Vec::with_capacity(paths.len());
    for (index, path) in paths.iter().enumerate() {
        let exists = path.exists();
        let mut size = 0u64;
        if exists {
            size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            // Keep the original file name but prefix with the index so two
            // files with the same name from different directories cannot clash.
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| format!("file{index}"));
            let stored = format!("{index:02}_{name}");
            std::fs::copy(path, dir.join(&stored))
                .map_err(|e| WinError::Other(format!("backup {}: {e}", path.display())))?;
            entries.push(BackupEntry {
                original: path.clone(),
                stored_as: stored,
                existed: true,
                size,
            });
        } else {
            entries.push(BackupEntry {
                original: path.clone(),
                stored_as: String::new(),
                existed: false,
                size,
            });
        }
    }

    let session = BackupSession {
        created_unix: created,
        label: label.to_string(),
        restore_sequence,
        entries,
        registry: Vec::new(),
        services: Vec::new(),
    };
    write_manifest(&dir, &session)?;
    Ok(session)
}

/// Save a session that captured machine-wide state instead of files — the
/// telemetry tweak and any future tune-up write through here.  The captured
/// values are passed in by the caller, which did the actual reading (the
/// session must be exact, so the caller reads the machine before applying).
pub fn backup_changes(
    label: &str,
    registry: Vec<RegistrySnapshot>,
    services: Vec<ServiceSnapshot>,
    restore_sequence: Option<i64>,
) -> Result<BackupSession> {
    let created = now_unix();
    let dir = backup_root().join(created.to_string());
    std::fs::create_dir_all(&dir)
        .map_err(|e| WinError::Other(format!("create backup dir: {e}")))?;
    let session = BackupSession {
        created_unix: created,
        label: label.to_string(),
        restore_sequence,
        entries: Vec::new(),
        registry,
        services,
    };
    write_manifest(&dir, &session)?;
    Ok(session)
}

fn write_manifest(dir: &Path, session: &BackupSession) -> Result<()> {
    let json = serde_json::to_string_pretty(session).map_err(|e| WinError::Other(e.to_string()))?;
    std::fs::write(dir.join("session.json"), json)
        .map_err(|e| WinError::Other(format!("write manifest: {e}")))?;
    Ok(())
}

/// Restore a session: captured files are copied back, files that did not
/// exist before are deleted, registry values are re-created or deleted, and
/// services are put back on their original start types.
pub fn restore_session(session: &BackupSession) -> Result<Vec<String>> {
    let dir = session.directory();
    let mut log = Vec::new();
    for entry in &session.entries {
        if entry.existed {
            let src = dir.join(&entry.stored_as);
            match std::fs::copy(&src, &entry.original) {
                Ok(_) => log.push(format!("restored {}", entry.original.display())),
                Err(e) => log.push(format!("FAILED {}: {e}", entry.original.display())),
            }
        } else if entry.original.exists() {
            match std::fs::remove_file(&entry.original) {
                Ok(()) => log.push(format!("removed {}", entry.original.display())),
                Err(e) => log.push(format!(
                    "FAILED to remove {}: {e}",
                    entry.original.display()
                )),
            }
        }
    }
    for entry in &session.registry {
        log.extend(restore_registry_entry(entry));
    }
    for snap in &session.services {
        log.extend(restore_service_snapshot(snap));
    }
    Ok(log)
}

/// Re-create one captured registry value, or delete it when it did not exist.
fn restore_registry_entry(entry: &RegistrySnapshot) -> Vec<String> {
    let describe = format!(
        "{}  ({})",
        entry.path,
        entry.name.as_deref().unwrap_or("<default>")
    );
    let root = match entry.root.to_uppercase().as_str() {
        "HKCU" => Root::CurrentUser,
        _ => Root::LocalMachine,
    };
    let Some(name) = entry.name.as_deref() else {
        // The default value is only restorable through raw handles; the saved
        // sessions we produce never touch it, so say so instead of guessing.
        return vec![format!(
            "FAILED {describe}: cannot restore the default value"
        )];
    };
    match &entry.previous {
        Some(prev) => match registry::open_for_write(root, &entry.path) {
            Ok(key) => match key.set_value_raw(Some(name), prev.ty, &prev.data) {
                Ok(()) => vec![format!("restored registry value {describe}")],
                Err(e) => vec![format!("FAILED registry value {describe}: {e}")],
            },
            Err(e) => vec![format!("FAILED registry value {describe}: {e}")],
        },
        None => {
            // The value did not exist before; remove it only if something
            // created it.  Opening the key first avoids creating an empty
            // key as a side effect of deleting a value that is already gone.
            let exists = registry::Key::open(root, &entry.path)
                .ok()
                .and_then(|k| k.value_raw(Some(name)).ok())
                .is_some();
            if !exists {
                return vec![format!("registry value {describe}: already absent")];
            }
            match registry::delete_value(root, &entry.path, name) {
                Ok(()) => {
                    vec![format!(
                        "deleted registry value {describe} (did not exist before)"
                    )]
                }
                Err(e) => vec![format!("FAILED registry value {describe}: {e}")],
            }
        }
    }
}

/// Re-apply one captured service start type.
fn restore_service_snapshot(snap: &ServiceSnapshot) -> Vec<String> {
    let Some(raw) = snap.previous_start_type else {
        return vec![format!(
            "service {}: absent at capture, nothing to restore",
            snap.name
        )];
    };
    let start = StartType::from_raw(raw, snap.previous_delayed);
    let Ok(scm) = ScManager::connect() else {
        return vec![format!(
            "FAILED service {}: could not connect to the SCM",
            snap.name
        )];
    };
    let Ok(svc) = scm.open_service(&snap.name, ACCESS_CHANGE_CONFIG) else {
        return vec![format!(
            "FAILED service {}: not found or not configurable",
            snap.name
        )];
    };
    match svc.set_start_type(start, None) {
        Ok(()) => vec![format!(
            "service {}: start type restored ({})",
            snap.name,
            start.label()
        )],
        Err(e) => vec![format!("FAILED service {}: {e}", snap.name)],
    }
}

/// All backup sessions on disk, newest first.
pub fn list_sessions() -> Vec<BackupSession> {
    let mut out = Vec::new();
    let Ok(read) = std::fs::read_dir(backup_root()) else {
        return out;
    };
    for entry in read.flatten() {
        let manifest = entry.path().join("session.json");
        if let Ok(text) = std::fs::read_to_string(&manifest) {
            if let Ok(session) = serde_json::from_str::<BackupSession>(&text) {
                out.push(session);
            }
        }
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.created_unix));
    out
}

/// Delete every backup session older than `keep_newest` sessions.
pub fn prune_sessions(keep_newest: usize) -> usize {
    let sessions = list_sessions();
    let mut removed = 0;
    for session in sessions.into_iter().skip(keep_newest) {
        let dir = session.directory();
        if std::fs::remove_dir_all(&dir).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Does this path currently hold one of our own binaries?
pub fn is_winrust_binary(path: &Path) -> bool {
    path.file_name()
        .map(|n| n.to_string_lossy().to_lowercase().starts_with("winrust"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_manifest_loads_with_empty_state() {
        // A manifest written before registry/service capture existed must
        // load — old installs on disk have none of the new fields.
        let legacy = r#"{
            "created_unix": 1700000000,
            "label": "old install",
            "restore_sequence": null,
            "entries": [{
                "original": "C:\\Windows\\System32\\Taskmgr.exe",
                "stored_as": "00_Taskmgr.exe",
                "existed": true,
                "size": 100
            }]
        }"#;
        let s: BackupSession = serde_json::from_str(legacy).unwrap();
        assert!(s.registry.is_empty());
        assert!(s.services.is_empty());
        assert_eq!(s.entries.len(), 1);
    }

    #[test]
    fn new_session_roundtrips() {
        let session = BackupSession {
            created_unix: 1700000001,
            label: "test".to_string(),
            restore_sequence: Some(42),
            entries: Vec::new(),
            registry: vec![RegistrySnapshot {
                root: "HKLM".to_string(),
                path: r"SOFTWARE\Policies\Microsoft\Windows\DataCollection".to_string(),
                name: Some("AllowTelemetry".to_string()),
                previous: Some(RegistryValue {
                    ty: 4,
                    data: 1u32.to_le_bytes().to_vec(),
                }),
            }],
            services: vec![ServiceSnapshot {
                name: "DiagTrack".to_string(),
                previous_start_type: Some(2),
                previous_delayed: true,
            }],
        };
        let json = serde_json::to_string(&session).unwrap();
        let back: BackupSession = serde_json::from_str(&json).unwrap();
        assert_eq!(back.registry.len(), 1);
        assert_eq!(back.services[0].previous_start_type, Some(2));
        assert!(back.services[0].previous_delayed);
        assert_eq!(back.registry[0].previous.as_ref().unwrap().data.len(), 4);
    }
}
