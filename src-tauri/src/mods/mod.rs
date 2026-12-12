//! Mod-management domain for the v0.8 milestone (M01–M04).
//!
//! This module is deliberately isolated: it is not reachable from IPC, the
//! adapter schema, the registry or the data-migration set. It holds pure
//! types, validation and analysis that the later service layer will use once
//! the shared runtime contracts are agreed. See `docs/MOD-SUPPORT-RESEARCH.md`
//! and `docs/MOD-MANAGEMENT-DESIGN.md`.
//!
//! Nothing here loads, executes or deploys a mod. Plugin bytes are only
//! hashed and their PE header is inspected.

pub mod domain;
pub mod plan;
