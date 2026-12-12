//! Mod-management domain for the v0.8 milestone (M01–M05).
//!
//! Still isolated from the application: nothing here is reachable from IPC,
//! the adapter schema, the registry, sessions or the data-migration set. It
//! holds the pure domain (validation, classification, analysis) and the
//! independent service pieces — the content-addressed library, profile
//! documents and digest-bound consent — that do not depend on the shared
//! runtime foundation. See `docs/MOD-SUPPORT-RESEARCH.md` and
//! `docs/MOD-MANAGEMENT-DESIGN.md`.
//!
//! Nothing here loads, executes or deploys a mod. Plugin bytes are only
//! copied, hashed and their PE header is inspected.

pub mod consent;
pub mod domain;
pub mod library;
pub mod plan;
pub mod profiles;
