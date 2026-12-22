//! Windows 11 diagnostic telemetry: off, and reversible.
//!
//! Diagnostic data upload is the one thing Windows does silently in the
//! background that changes nothing about how the OS works.  Two knobs make it
//! actually stop:
//!
//! * the group policy `AllowTelemetry = 0` under
//!   `HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection` — the same
//!   setting as "Allow Diagnostic Data → Never send diagnostic data";
//! * the `DiagTrack` service ("Connected User Experiences and Telemetry")
//!   stopped and disabled.  Stopping it alone would not stop Windows
//!   restarting it, so the start type is changed too.
//!
//! This module only decides what the machine should look like and how to get
//! there.  The machine's prior state is captured by the caller and persisted
//! by [`crate::restore::backup_changes`], so the whole operation stays
//! undoable from the backup list.

use crate::registry::{self, Root};
use crate::restore::{RegistrySnapshot, RegistryValue, ServiceSnapshot};
use crate::service::{
    ScManager, StartType, ACCESS_CHANGE_CONFIG, ACCESS_QUERY_CONFIG, ACCESS_QUERY_STATUS,
    ACCESS_STOP,
};

/// Group-policy key holding the diagnostic-data policy.
pub const POLICY_PATH: &str = r"SOFTWARE\Policies\Microsoft\Windows\DataCollection";
/// The policy value itself.
pub const ALLOW_TELEMETRY: &str = "AllowTelemetry";
/// The service that uploads the data.
pub const DIAGTRACK: &str = "DiagTrack";

/// Everything the machine looked like before the tweak, captured in one shot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TelemetrySnapshot {
    /// `AllowTelemetry` value before the change; `None` = not set.
    pub allow_telemetry: Option<u32>,
    /// `DiagTrack` start type before the change (raw `SERVICE_*` number);
    /// `None` = service absent.
    pub diag_track_start: Option<u32>,
    /// Whether `DiagTrack` was delayed-auto-start at capture time.
    pub diag_track_delayed: bool,
}

impl TelemetrySnapshot {
    /// True when Windows will not send diagnostic data: policy at zero and
    /// DiagTrack disabled (a missing service counts as off — there is
    /// nothing left to upload).
    pub fn is_off(&self) -> bool {
        if self.allow_telemetry != Some(0) {
            return false;
        }
        match self.diag_track_start {
            Some(s) => s == StartType::Disabled.raw(),
            None => true,
        }
    }

    /// The registry entries to capture for the backup session.
    pub fn registry_snapshots(&self) -> Vec<RegistrySnapshot> {
        vec![RegistrySnapshot {
            root: "HKLM".to_string(),
            path: POLICY_PATH.to_string(),
            name: Some(ALLOW_TELEMETRY.to_string()),
            previous: self.allow_telemetry.map(|v| RegistryValue {
                ty: windows_sys::Win32::System::Registry::REG_DWORD,
                data: v.to_le_bytes().to_vec(),
            }),
        }]
    }

    /// The services to capture for the backup session.
    pub fn service_snapshots(&self) -> Vec<ServiceSnapshot> {
        vec![ServiceSnapshot {
            name: DIAGTRACK.to_string(),
            previous_start_type: self.diag_track_start,
            previous_delayed: self.diag_track_delayed,
        }]
    }
}

/// Read the machine as it is right now.
pub fn snapshot() -> TelemetrySnapshot {
    let allow_telemetry = registry::Key::open(Root::LocalMachine, POLICY_PATH)
        .ok()
        .and_then(|k| k.u32(ALLOW_TELEMETRY));
    let (diag_track_start, diag_track_delayed) = diag_track_config();
    TelemetrySnapshot {
        allow_telemetry,
        diag_track_start,
        diag_track_delayed,
    }
}

fn diag_track_config() -> (Option<u32>, bool) {
    let Ok(scm) = ScManager::connect() else {
        return (None, false);
    };
    let Ok(svc) = scm.open_service(DIAGTRACK, ACCESS_QUERY_CONFIG) else {
        return (None, false);
    };
    (
        svc.start_type().map(|t| t.raw()),
        svc.delayed_auto_start().unwrap_or(false),
    )
}

/// Stop and disable DiagTrack, then set the policy.  Partial failure is
/// reported, not propagated as an error: the policy alone already stops the
/// upload, so a missing or unmanageable DiagTrack must not hide the change.
pub fn apply() -> crate::error::Result<Vec<String>> {
    let mut actions = Vec::new();

    // 1. The policy is what actually stops the upload.
    let key = registry::open_for_write(Root::LocalMachine, POLICY_PATH)?;
    key.set_u32(ALLOW_TELEMETRY, 0)?;
    actions.push(format!("HKLM\\{POLICY_PATH}: {ALLOW_TELEMETRY} = 0"));

    // 2. DiagTrack: stop it (the service will restart itself otherwise), then
    //    disable it.  A missing service is reported, not fatal.
    match ScManager::connect() {
        Ok(scm) => match scm.open_service(DIAGTRACK, ACCESS_STOP | ACCESS_QUERY_STATUS) {
            Ok(svc) => {
                let _ = svc.stop(); // best-effort: already stopped is fine
                match scm.open_service(DIAGTRACK, ACCESS_CHANGE_CONFIG) {
                    Ok(config_svc) => {
                        config_svc.set_start_type(StartType::Disabled, None)?;
                        actions.push(format!("{DIAGTRACK}: stopped and disabled"));
                    }
                    Err(e) => actions.push(format!(
                        "{DIAGTRACK}: start type not changed ({e})"
                    )),
                }
            }
            Err(e) => actions.push(format!(
                "{DIAGTRACK}: not found or not configurable ({e})"
            )),
        },
        Err(e) => actions.push(format!("{DIAGTRACK}: SCM unavailable ({e})")),
    }

    Ok(actions)
}
