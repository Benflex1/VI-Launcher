//! Execution policy.
//!
//! A runtime may require host capabilities (Wayland, Bubblewrap, systemd,
//! Proton, …). The user may additionally request a protection level in
//! `host.json`. Missing requirements produce an actionable error; an
//! explicitly requested protection is never silently downgraded.

use crate::capabilities::{self, HostCapabilities};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ExecutionMode {
    /// No extra launcher-level protection; the runtime's own wrapper decides.
    #[default]
    Standard,
    /// Require a systemd user scope for supervision.
    Managed,
    /// Require sandbox tooling. The runtime wrapper still owns the policy.
    Sandboxed,
}

impl ExecutionMode {
    pub fn extra_requirements(self) -> &'static [&'static str] {
        match self {
            Self::Standard => &[],
            Self::Managed => &[capabilities::SYSTEMD],
            Self::Sandboxed => &[capabilities::BUBBLEWRAP],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionPlan {
    pub mode: ExecutionMode,
    /// A systemd scope is expected for this session.
    pub managed: bool,
    /// Sandbox tooling is required. The runtime wrapper still owns the policy.
    pub sandbox_required: bool,
}

pub fn plan(
    mode: ExecutionMode,
    runtime_requires: &[String],
    capabilities: &HostCapabilities,
) -> Result<ExecutionPlan, String> {
    let mut required: Vec<&str> = runtime_requires.iter().map(String::as_str).collect();
    for id in mode.extra_requirements() {
        if !required.contains(id) {
            required.push(id);
        }
    }
    let missing = capabilities.missing(&required);
    if !missing.is_empty() {
        return Err(format!(
            "This launch needs unavailable capabilities: {}. Install or enable them, \
             choose a different runtime, or change \"execution\" in host.json.",
            missing.join("; ")
        ));
    }
    Ok(ExecutionPlan {
        mode,
        managed: required.contains(&capabilities::SYSTEMD),
        sandbox_required: required.contains(&capabilities::BUBBLEWRAP),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capabilities::Capability;

    fn caps(available: &[&'static str]) -> HostCapabilities {
        HostCapabilities::from_items(
            capabilities::KNOWN
                .iter()
                .map(|id| Capability {
                    id,
                    label: id,
                    available: available.contains(id),
                    detail: if available.contains(id) {
                        "ready"
                    } else {
                        "missing"
                    }
                    .into(),
                    hint: "",
                })
                .collect(),
        )
    }

    #[test]
    fn standard_execution_needs_nothing() {
        let plan = plan(ExecutionMode::Standard, &[], &caps(&[])).unwrap();
        assert!(!plan.managed && !plan.sandbox_required);
    }

    #[test]
    fn optional_missing_capabilities_never_block() {
        let plan = plan(ExecutionMode::Standard, &[], &caps(&["audio"])).unwrap();
        assert_eq!(plan.mode, ExecutionMode::Standard);
    }

    #[test]
    fn runtime_requirements_are_enforced_with_actionable_reasons() {
        let error = plan(ExecutionMode::Standard, &["wayland".to_owned()], &caps(&[])).unwrap_err();
        assert!(error.contains("wayland") && error.contains("host.json"));
        assert!(
            plan(
                ExecutionMode::Standard,
                &["wayland".to_owned()],
                &caps(&["wayland"])
            )
            .is_ok()
        );
    }

    #[test]
    fn requested_protection_is_never_downgraded() {
        assert!(plan(ExecutionMode::Managed, &[], &caps(&[])).is_err());
        assert!(plan(ExecutionMode::Sandboxed, &[], &caps(&[])).is_err());
        let managed = plan(ExecutionMode::Managed, &[], &caps(&["systemd"])).unwrap();
        assert!(managed.managed);
        let sandboxed = plan(ExecutionMode::Sandboxed, &[], &caps(&["bubblewrap"])).unwrap();
        assert!(sandboxed.sandbox_required);
    }

    #[test]
    fn unknown_requirements_are_rejected() {
        let error = plan(
            ExecutionMode::Standard,
            &["future-feature".to_owned()],
            &caps(&[]),
        )
        .unwrap_err();
        assert!(error.contains("unknown capability"));
    }
}
