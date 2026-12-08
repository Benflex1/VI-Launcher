//! Launch behavior profiles.
//!
//! Shared launch logic stays generic. Runtime-specific environment conventions are
//! contained here and selected by a manifest's `launchProfile` ID.

use crate::adapters::Adapter;
use crate::session::LaunchKind;
use std::process::Command;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LaunchProfile {
    #[default]
    Generic,
    Cnf,
}

impl LaunchProfile {
    pub fn from_id(id: &str) -> Self {
        match id {
            "cnf" => Self::Cnf,
            _ => Self::Generic,
        }
    }

    /// Applied before task arguments, so it also covers benchmark and shader jobs.
    pub fn session_env(self, command: &mut Command, adapter: &Adapter) {
        if self == Self::Cnf && adapter.cnf_memory_watchdog {
            command.env("CNF_WATCHDOG", "0");
        }
    }

    /// Applied after the graphics options, only for diagnostic gameplay.
    pub fn diagnostic_env(self, command: &mut Command, adapter: &Adapter, kind: LaunchKind) {
        if self == Self::Cnf && kind == LaunchKind::DiagnosticPlay && adapter.detailed_timing {
            command.env("CNF_PRESENT_TIMING", "1");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cnf_profile_is_opt_in_and_generic_does_nothing() {
        let adapter = crate::adapters::roster(false)
            .into_iter()
            .find(|adapter| adapter.id == "cnf-v118-stream")
            .unwrap();
        let mut command = Command::new("bash");
        LaunchProfile::Generic.session_env(&mut command, &adapter);
        assert_eq!(command.get_envs().count(), 0);
        LaunchProfile::Cnf.session_env(&mut command, &adapter);
        assert!(command.get_envs().any(|(name, _)| name == "CNF_WATCHDOG"));
        let mut diagnostic = Command::new("bash");
        LaunchProfile::Cnf.diagnostic_env(&mut diagnostic, &adapter, LaunchKind::DiagnosticPlay);
        assert!(
            diagnostic
                .get_envs()
                .any(|(name, _)| name == "CNF_PRESENT_TIMING")
        );
        let mut play = Command::new("bash");
        LaunchProfile::Cnf.diagnostic_env(&mut play, &adapter, LaunchKind::Play);
        assert_eq!(play.get_envs().count(), 0);
    }
}
