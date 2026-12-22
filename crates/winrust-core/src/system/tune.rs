//! Privacy & maintenance tweaks for the machine: small, reversible changes a
//! desktop wants — the telemetry switch, the ads/tips push, the Start menu
//! feed, the print spooler and Delivery Optimization.
//!
//! Every tweak is applied by the launcher from a card in the Maintenance tab,
//! owns exactly one backup session, and is fully undoable from the backup
//! list.  This module only decides what the machine should look like and how
//! to get there; the launcher decides when.

use crate::error::Result;
use crate::registry::{self, Root};
use crate::restore::{RegistrySnapshot, RegistryValue, ServiceSnapshot};
use crate::service::{
    ScManager, StartType, ACCESS_CHANGE_CONFIG, ACCESS_QUERY_CONFIG, ACCESS_QUERY_STATUS,
    ACCESS_STOP,
};

/// A tweak the machine can apply.  The `id()` string is the stable key used
/// in logs and in the backup sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tweak {
    /// Windows 11 diagnostic telemetry: policy `AllowTelemetry = 0` + `DiagTrack`
    /// stopped and disabled.
    Telemetry,
    /// Ads & tips push: `dmwappushservice` stopped and disabled.
    AdsPush,
    /// Start menu feed: `ShowNewsAndInterests = 0` under HKCU (the feed is
    /// per-user, so no admin is needed).
    StartFeed,
    /// Print spooler: `Spooler` stopped and disabled — but only when the
    /// machine has no printers; otherwise it is left alone.
    Spooler,
    /// Delivery Optimization: policy `DODownloadMode = 1` (LAN only) + the
    /// `DoSvc` service stopped and disabled.
    DeliveryOptimization,
}

impl Tweak {
    pub const ALL: [Tweak; 5] = [
        Tweak::Telemetry,
        Tweak::AdsPush,
        Tweak::StartFeed,
        Tweak::Spooler,
        Tweak::DeliveryOptimization,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Tweak::Telemetry => "telemetry",
            Tweak::AdsPush => "ads-push",
            Tweak::StartFeed => "start-feed",
            Tweak::Spooler => "spooler",
            Tweak::DeliveryOptimization => "delivery-optimization",
        }
    }

    /// Which services the tweak manages.  An empty list is valid: the tweak
    /// only touches the registry.
    pub fn services(self) -> &'static [&'static str] {
        match self {
            Tweak::Telemetry => &["DiagTrack"],
            Tweak::AdsPush => &["dmwappushservice"],
            Tweak::StartFeed => &[],
            Tweak::Spooler => &["Spooler"],
            Tweak::DeliveryOptimization => &["DoSvc"],
        }
    }

    /// Whether this tweak needs an elevated process.
    pub fn needs_admin(self) -> bool {
        !matches!(self, Tweak::StartFeed)
    }

    /// The registry key this tweak owns, if any: (root, path, value, expected).
    pub fn registry_target(self) -> Option<(Root, &'static str, &'static str, u32)> {
        match self {
            Tweak::Telemetry => Some((
                Root::LocalMachine,
                r"SOFTWARE\Policies\Microsoft\Windows\DataCollection",
                "AllowTelemetry",
                0,
            )),
            Tweak::StartFeed => Some((
                Root::CurrentUser,
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
                "ShowNewsAndInterests",
                0,
            )),
            Tweak::DeliveryOptimization => Some((
                Root::LocalMachine,
                r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization",
                "DODownloadMode",
                1,
            )),
            _ => None,
        }
    }

    /// English title — also the i18n lookup key.
    pub fn title(self) -> &'static str {
        match self {
            Tweak::Telemetry => "Windows 11 telemetry",
            Tweak::AdsPush => "Ads & tips push",
            Tweak::StartFeed => "Start menu feed",
            Tweak::Spooler => "Print spooler",
            Tweak::DeliveryOptimization => "Delivery Optimization",
        }
    }

    /// One-line English description — also the i18n lookup key.
    pub fn description(self) -> &'static str {
        match self {
            Tweak::Telemetry => {
                "Never sends diagnostic data: AllowTelemetry = 0 and DiagTrack disabled."
            }
            Tweak::AdsPush => {
                "Delivers ads and tips in the background — disabling it stops the push."
            }
            Tweak::StartFeed => "Hides the News & Interests feed in the Start menu.",
            Tweak::Spooler => {
                "Nothing prints while this is disabled. Re-enable it if you have a printer."
            }
            Tweak::DeliveryOptimization => {
                "LAN-only mode: updates are fetched on the same network, not from the Internet."
            }
        }
    }

    /// English label for the apply button — also the i18n lookup key.
    pub fn apply_label(self) -> &'static str {
        match self {
            Tweak::Telemetry => "Disable Windows 11 telemetry",
            Tweak::AdsPush => "Disable Ads & tips push",
            Tweak::StartFeed => "Hide Start menu feed",
            Tweak::Spooler => "Disable print spooler",
            Tweak::DeliveryOptimization => "Set to LAN mode",
        }
    }
}

/// What the machine looked like and right now, captured in one shot.
#[derive(Debug, Clone)]
pub struct TweakCapture {
    pub tweak: Tweak,
    /// Is the tweak in effect on the machine right now?
    pub active: bool,
    pub registry: Vec<RegistrySnapshot>,
    pub services: Vec<ServiceSnapshot>,
}

/// The outcome of applying a tweak.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TweakOutcome {
    /// The machine changed; the lines describe what happened.
    Applied(Vec<String>),
    /// Nothing changed (e.g. the machine has printers and Spooler was left on);
    /// the lines describe why.
    Skipped(Vec<String>),
}

/// Read the machine as it is right now.
pub fn snapshot(tweak: Tweak) -> TweakCapture {
    let mut registry = Vec::new();
    let mut services = Vec::new();

    if let Some((root, path, name, _expected)) = tweak.registry_target() {
        let previous = registry::Key::open(root, path)
            .ok()
            .and_then(|k| k.u32(name));
        registry.push(RegistrySnapshot {
            root: root_name(root).to_string(),
            path: path.to_string(),
            name: Some(name.to_string()),
            previous: previous.map(|v| RegistryValue {
                ty: windows_sys::Win32::System::Registry::REG_DWORD,
                data: v.to_le_bytes().to_vec(),
            }),
        });
    }

    for name in tweak.services() {
        let (start, delayed) = service_config(name);
        services.push(ServiceSnapshot {
            name: name.to_string(),
            previous_start_type: start,
            previous_delayed: delayed,
        });
    }

    let active = is_active(tweak, &registry, &services);
    TweakCapture {
        tweak,
        active,
        registry,
        services,
    }
}

fn root_name(root: Root) -> &'static str {
    match root {
        Root::LocalMachine => "HKLM",
        Root::CurrentUser => "HKCU",
    }
}

fn service_config(name: &str) -> (Option<u32>, bool) {
    let Ok(scm) = ScManager::connect() else {
        return (None, false);
    };
    let Ok(svc) = scm.open_service(name, ACCESS_QUERY_CONFIG) else {
        return (None, false);
    };
    (
        svc.start_type().map(|t| t.raw()),
        svc.delayed_auto_start().unwrap_or(false),
    )
}

/// Read a DWORD payload back out of a captured registry value.
fn raw_u32(previous: &Option<RegistryValue>) -> Option<u32> {
    let p = previous.as_ref()?;
    if p.data.len() >= 4 {
        Some(u32::from_le_bytes([
            p.data[0], p.data[1], p.data[2], p.data[3],
        ]))
    } else {
        None
    }
}

/// True when every service the tweak manages is already disabled (or absent —
/// absent is inert).
pub fn service_inert(services: &[ServiceSnapshot]) -> bool {
    services.iter().all(|s| match s.previous_start_type {
        Some(raw) => raw == StartType::Disabled.raw(),
        None => true,
    })
}

/// True when the tweak is in effect on the machine right now.
fn is_active(tweak: Tweak, registry: &[RegistrySnapshot], services: &[ServiceSnapshot]) -> bool {
    if let Some((_, _, _, expected)) = tweak.registry_target() {
        // Exactly one registry entry is captured — the tweak's target.
        let core_ok = registry
            .first()
            .map(|r| raw_u32(&r.previous) == Some(expected))
            .unwrap_or(false);
        if !core_ok {
            return false;
        }
    }
    service_inert(services)
}

/// How many printers the machine knows about.  `None` = couldn't determine.
pub fn printer_count() -> Option<u32> {
    // `PRINTER_INFO_4` — the level that returns immediately from the
    // registry cache without any RPC, documented value 4.
    const PRINTER_INFO_4: u32 = 4;
    use windows_sys::Win32::Printing::PrintSpooler::EnumPrintersW;
    // First call: no buffer — Windows returns the required buffer size.
    let mut needed = 0u32;
    let mut returned = 0u32;
    // PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS — local printers plus
    // remote printers the user has connected to.
    const PRINTER_FLAGS: u32 = 0x06;
    let ok = unsafe {
        EnumPrintersW(
            PRINTER_FLAGS,
            std::ptr::null(),
            PRINTER_INFO_4,
            std::ptr::null_mut(),
            0,
            &mut needed,
            &mut returned,
        )
    };
    if ok != 0 {
        return Some(returned);
    }
    if needed == 0 {
        // Nothing required — but the API returned 0, which is ambiguous: treat
        // as "unknown" rather than "no printers" so the spooler is not
        // disabled behind a guess.
        return None;
    }
    // The required size is small; a generous ceiling keeps anything absurd out.
    let Ok(buf_len) = usize::try_from(needed) else {
        return None;
    };
    if buf_len > 4 * 1024 * 1024 {
        return None;
    }
    let mut buf = vec![0u8; buf_len];
    let ok = unsafe {
        EnumPrintersW(
            PRINTER_FLAGS,
            std::ptr::null(),
            PRINTER_INFO_4,
            buf.as_mut_ptr(),
            buf_len as u32,
            &mut needed,
            &mut returned,
        )
    };
    if ok == 0 {
        return None;
    }
    Some(returned)
}

/// Apply the tweak.  Partial failure is reported line by line rather than
/// propagated: the service the launcher can find may be absent while the
/// policy write is still meaningful.
pub fn apply(tweak: Tweak) -> Result<TweakOutcome> {
    let mut actions = Vec::new();

    // 1. The Spooler is a gate-keeper tweak: never stop a printer if any
    //    printer exists.
    if tweak == Tweak::Spooler {
        match printer_count() {
            Some(0) => {}
            Some(n) => {
                return Ok(TweakOutcome::Skipped(vec![format!(
                    "printers found ({n}) — Spooler left running"
                )]))
            }
            None => {
                return Ok(TweakOutcome::Skipped(vec![
                    "could not determine printers — Spooler left running".to_string(),
                ]))
            }
        }
    }

    // 2. The policy write is what actually stops the upload.
    if let Some((root, path, name, expected)) = tweak.registry_target() {
        let key = registry::open_for_write(root, path)?;
        key.set_u32(name, expected)?;
        actions.push(format!("{}\\{path}: {name} = {expected}", root_name(root)));
    }

    // 3. Stop + disable each managed service (best-effort stop, then config).
    for name in tweak.services() {
        apply_service_disabled(name, &mut actions)?;
    }

    Ok(TweakOutcome::Applied(actions))
}

fn apply_service_disabled(name: &str, actions: &mut Vec<String>) -> Result<()> {
    let scm = ScManager::connect()?;
    match scm.open_service(name, ACCESS_STOP | ACCESS_QUERY_STATUS) {
        Ok(svc) => {
            let _ = svc.stop(); // best-effort: already stopped is fine
            match scm.open_service(name, ACCESS_CHANGE_CONFIG) {
                Ok(config_svc) => {
                    config_svc.set_start_type(StartType::Disabled, None)?;
                    actions.push(format!("{name}: stopped and disabled"));
                }
                Err(e) => actions.push(format!("{name}: start type not changed ({e})")),
            }
        }
        Err(e) => actions.push(format!("{name}: not found or not configurable ({e})")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tweak_has_a_distinct_identity() {
        let mut ids = std::collections::HashSet::new();
        let mut titles = std::collections::HashSet::new();
        for t in Tweak::ALL {
            assert!(ids.insert(t.id()), "duplicate id {}", t.id());
            assert!(titles.insert(t.title()), "duplicate title {}", t.title());
        }
        assert_eq!(ids.len(), Tweak::ALL.len());
    }

    #[test]
    fn services_are_named_once_each() {
        // No tweak may manage the same service twice; the captured services
        // would be restored twice and the backup list would show duplicates.
        let mut services = std::collections::HashSet::new();
        for t in Tweak::ALL {
            for s in t.services() {
                assert!(services.insert(s), "service {} claimed twice", s);
            }
        }
    }

    #[test]
    fn only_the_feed_needs_no_admin() {
        assert!(!Tweak::StartFeed.needs_admin());
        for t in Tweak::ALL {
            if t != Tweak::StartFeed {
                assert!(t.needs_admin(), "{:?} should need admin", t);
            }
        }
    }

    #[test]
    fn feed_has_an_hkcu_target() {
        let (root, path, name, _expected) = Tweak::StartFeed.registry_target().unwrap();
        assert_eq!(root, Root::CurrentUser);
        assert_eq!(name, "ShowNewsAndInterests");
        assert!(path.contains("Explorer"));
    }

    #[test]
    fn telemetry_policy_target_is_hklm_and_matches_restore_semantics() {
        let (root, path, name, expected) = Tweak::Telemetry.registry_target().unwrap();
        assert_eq!(root, Root::LocalMachine);
        assert_eq!(path, r"SOFTWARE\Policies\Microsoft\Windows\DataCollection");
        assert_eq!(name, "AllowTelemetry");
        assert_eq!(expected, 0);
    }

    #[test]
    fn delivery_optimization_target_is_hklm_lan_mode() {
        let (root, path, name, expected) = Tweak::DeliveryOptimization.registry_target().unwrap();
        assert_eq!(root, Root::LocalMachine);
        assert_eq!(
            path,
            r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization"
        );
        assert_eq!(name, "DODownloadMode");
        assert_eq!(expected, 1);
    }
}
