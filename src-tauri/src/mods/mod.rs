//! Mod-management domain for the v0.8 milestone (M01–M05).
//!
//! Still isolated from the application: nothing here is reachable from IPC,
//! the adapter schema, the registry, sessions or the data-migration set. It
//! holds the pure domain (validation, classification, analysis), the
//! content-addressed library (folder and archive import), profile documents,
//! digest-bound consent and transactional deployment generations. It builds
//! only on the shared runtime foundation (`archive`, `staging`,
//! `transaction`, `contract`, `mod_contract`); see
//! `docs/RUNTIME-MOD-CONTRACT.md` and `docs/MOD-MANAGEMENT-DESIGN.md`.
//!
//! `catalogue` and `pictures` are the list of mods the launcher can offer; they
//! install nothing. `offer` works out what installing one of them does and does
//! it, with the package `package` makes from the downloaded file.
//!
//! `community` reads the list for native Linux runtimes, `native` puts the
//! package of a mod in it together, and `compile` builds the ones that come as
//! source, in a container.
//!
//! `sets` is a list of mods as one line of text, to share or to take to another
//! runtime.
//!
//! `files` is the folder of a mod profile that a session writes in, and
//! `suspects` names the mods that may have made one fail.
//!
//! Nothing here loads or executes a mod; only `compile` runs code of one, and
//! that has none of the user's files. Plugin bytes are only copied, hashed
//! and their PE header is inspected; deployments stay in launcher data and
//! reach a session only through `ModLaunch::authorize`, which refuses while
//! no reviewed, verified mod contract exists.

pub mod catalogue;
pub mod commands;
pub mod community;
pub mod compile;
pub mod consent;
pub mod deploy;
pub mod domain;
pub mod files;
pub mod gallery;
pub mod library;
pub mod native;
pub mod offer;
pub mod package;
pub mod pictures;
pub mod plan;
pub mod profiles;
pub mod service;
pub mod sets;
pub mod suspects;
