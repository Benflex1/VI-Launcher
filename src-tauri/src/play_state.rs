//! What Play shows: one state with one main action, decided here and not by
//! the page.
//!
//! A start holds the engine until its session exists, and an install runs
//! outside of it. [`Starting`] and [`runtime_install::progress`] can therefore
//! be read without the engine.

use crate::cancel::CancelToken;
use crate::mod_contract::LoadedMods;
use crate::mods::suspects::Suspects;
use crate::needs::Missing;
use crate::runtime_install;
use crate::session::{LaunchKind, Summary};
use serde::Serialize;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PlayState {
    /// The session was asked to end.
    Stopping,
    /// On the way to a running game, or a job the game has to wait for.
    /// Cancel ends it.
    Preparing {
        task: Task,
        phase: String,
        received: u64,
        /// 0 while the end is not known.
        total: u64,
    },
    Running,
    /// Nothing can start. `fix` is what the page offers to do about it.
    Blocked {
        reason: String,
        fix: Option<Fix>,
    },
    /// The launcher can get what the runtime lacks.
    SetupMissing {
        missing: Missing,
    },
    /// The last start or session since the launcher opened. `session` has a
    /// log, if there was one.
    Failed {
        reason: String,
        session: Option<String>,
        /// The session had mods on.
        mods: Option<Suspects>,
        /// The version to go back to: the present one replaced it and has not
        /// gone well yet.
        previous: Option<String>,
    },
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Task {
    Start,
    SetUp,
    Shaders,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Fix {
    /// Trust the files as they are now, and play.
    Accept,
    GameFolder,
    Runtimes,
    /// The user has to do something first.
    CheckAgain,
}

impl PlayState {
    pub fn starting(phase: &str) -> Self {
        Self::Preparing {
            task: Task::Start,
            phase: phase.into(),
            received: 0,
            total: 0,
        }
    }

    pub fn setting_up(progress: runtime_install::Progress) -> Self {
        Self::Preparing {
            task: Task::SetUp,
            phase: progress.phase,
            received: progress.received,
            total: progress.total,
        }
    }

    /// `playing`: the game itself was seen (see [`crate::session::Active`]).
    pub fn of_session(session: &Summary, playing: bool) -> Self {
        let shaders = session.kind == LaunchKind::PrepareShaders;
        if session.outcome == "Stopping" {
            return Self::Stopping;
        }
        if !shaders && (playing || !session.kind.gameplay()) {
            return Self::Running;
        }
        let (phase, received, total) = match &session.progress {
            Some(progress) if shaders || progress.unfinished() => progress.parts(),
            _ if shaders => ("Starting", 0, 0),
            _ if session.waits_for_umu() => ("Getting what umu-launcher needs", 0, 0),
            _ => ("Starting the game", 0, 0),
        };
        Self::Preparing {
            task: if shaders { Task::Shaders } else { Task::Start },
            phase: phase.into(),
            received,
            total,
        }
    }
}

/// What can stand between a runtime and the game.
#[derive(Debug, Default)]
pub struct Obstacles<'a> {
    pub name: &'a str,
    /// Why the runtime cannot be used, other than for what is below.
    pub unusable: Option<String>,
    /// Game files that are not in the game folder.
    pub game_files: Vec<String>,
    pub missing: Option<Missing>,
    /// What the computer cannot do, and what to do about it.
    pub capabilities: Option<String>,
    /// Its files changed since they were reviewed or trusted.
    pub changed: bool,
}

impl Obstacles<'_> {
    /// The first one to deal with. What cannot be used at all comes before
    /// what takes a download, and a question about trust is the last one: it
    /// starts the game.
    pub fn first(self) -> Option<PlayState> {
        let blocked = |reason, fix| {
            Some(PlayState::Blocked {
                reason,
                fix: Some(fix),
            })
        };
        if let Some(reason) = self.unusable {
            return blocked(reason, Fix::Runtimes);
        }
        if !self.game_files.is_empty() {
            return blocked(
                format!(
                    "The game folder has no {}. Choose the folder that contains your game.",
                    self.game_files.join(" and no ")
                ),
                Fix::GameFolder,
            );
        }
        if let Some(missing) = self.missing {
            return match (&missing.command, &missing.help) {
                (None, Some(help)) if !missing.packages.is_empty() => blocked(
                    format!(
                        "{} needs {}. {help}",
                        self.name,
                        missing.packages.join(" and ")
                    ),
                    Fix::CheckAgain,
                ),
                _ => Some(PlayState::SetupMissing { missing }),
            };
        }
        if let Some(reason) = self.capabilities {
            return blocked(reason, Fix::CheckAgain);
        }
        self.changed.then(|| PlayState::Blocked {
            reason: format!("{} changed since it was trusted.", self.name),
            fix: Some(Fix::Accept),
        })
    }
}

/// The last start or session of a runtime that did not end well.
#[derive(Clone, Debug)]
pub struct Failure {
    pub runtime: String,
    pub reason: String,
    pub session: Option<String>,
    pub mods: Option<(LoadedMods, Suspects)>,
    pub previous: Option<String>,
}

#[derive(Debug)]
struct Begun {
    phase: &'static str,
    cancel: CancelToken,
}

/// The start under way, if any. One at a time.
#[derive(Clone, Debug, Default)]
pub struct Starting(Arc<Mutex<Option<Begun>>>);

impl Starting {
    pub fn begin(&self) -> Result<Start, String> {
        let mut begun = self.0.lock().map_err(|_| "Start state unavailable")?;
        if begun.is_some() {
            return Err("The game is already starting.".into());
        }
        let cancel = CancelToken::new();
        *begun = Some(Begun {
            phase: "Getting ready",
            cancel: cancel.clone(),
        });
        Ok(Start {
            starting: self.clone(),
            cancel,
            over: false,
        })
    }

    pub fn phase(&self) -> Option<&'static str> {
        let begun = self.0.lock().ok()?;
        begun.as_ref().map(|begun| begun.phase)
    }

    /// Whether there was a start to cancel.
    pub fn cancel(&self) -> bool {
        let Ok(begun) = self.0.lock() else {
            return false;
        };
        if let Some(begun) = begun.as_ref() {
            begun.cancel.cancel();
        }
        begun.is_some()
    }
}

/// One start, from the click until its session exists or it gave up.
#[derive(Debug)]
pub struct Start {
    starting: Starting,
    cancel: CancelToken,
    over: bool,
}

impl Start {
    /// A start that nobody watches or cancels.
    pub fn alone() -> Self {
        Self {
            starting: Starting::default(),
            cancel: CancelToken::new(),
            over: false,
        }
    }

    /// For work that takes a while within one part.
    pub fn token(&self) -> &CancelToken {
        &self.cancel
    }

    /// Goes on with the next part, unless the start was cancelled.
    pub fn phase(&self, phase: &'static str) -> Result<(), String> {
        if let Ok(mut begun) = self.starting.0.lock()
            && let Some(begun) = begun.as_mut()
        {
            begun.phase = phase;
        }
        self.cancel.check()
    }

    /// Ends the start and tells whether it was cancelled. From here on Cancel
    /// means the session.
    pub fn end(mut self) -> bool {
        self.finish();
        self.cancel.is_cancelled()
    }

    /// Once only: the next start may have begun already.
    fn finish(&mut self) {
        if !std::mem::replace(&mut self.over, true)
            && let Ok(mut begun) = self.starting.0.lock()
        {
            *begun = None;
        }
    }
}

impl Drop for Start {
    fn drop(&mut self) {
        self.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cancel::CANCELLED;

    fn missing(command: Option<&str>) -> Missing {
        Missing {
            packages: vec!["bubblewrap", "python"],
            command: command.map(Into::into),
            help: Some("Run this in a terminal: …".into()),
            ..Missing::default()
        }
    }

    fn blocked(reason: &str, fix: Fix) -> Option<PlayState> {
        Some(PlayState::Blocked {
            reason: reason.into(),
            fix: Some(fix),
        })
    }

    #[test]
    fn the_first_obstacle_is_the_one_to_deal_with() {
        let all = || Obstacles {
            name: "LarpCity",
            unusable: Some("Runtime executable is missing.".into()),
            game_files: vec!["shaders.rpf".into(), "game.exe".into()],
            missing: Some(missing(Some("pacman -S bubblewrap python"))),
            capabilities: Some("LarpCity needs Wayland.".into()),
            changed: true,
        };
        assert_eq!(
            all().first(),
            blocked("Runtime executable is missing.", Fix::Runtimes)
        );
        let usable = || Obstacles {
            unusable: None,
            ..all()
        };
        assert_eq!(
            usable().first(),
            blocked(
                "The game folder has no shaders.rpf and no game.exe. Choose the folder that contains your game.",
                Fix::GameFolder
            )
        );
        let with_game = || Obstacles {
            game_files: vec![],
            ..usable()
        };
        assert_eq!(
            with_game().first(),
            Some(PlayState::SetupMissing {
                missing: missing(Some("pacman -S bubblewrap python"))
            })
        );
        // Set up cannot get these, so it is not offered.
        let by_hand = Obstacles {
            missing: Some(missing(None)),
            ..with_game()
        };
        assert_eq!(
            by_hand.first(),
            blocked(
                "LarpCity needs bubblewrap and python. Run this in a terminal: …",
                Fix::CheckAgain
            )
        );
        let set_up = || Obstacles {
            missing: None,
            ..with_game()
        };
        assert_eq!(
            set_up().first(),
            blocked("LarpCity needs Wayland.", Fix::CheckAgain)
        );
        let changed = Obstacles {
            capabilities: None,
            ..set_up()
        };
        assert_eq!(
            changed.first(),
            blocked("LarpCity changed since it was trusted.", Fix::Accept)
        );
        assert_eq!(Obstacles::default().first(), None);
    }

    #[test]
    fn a_second_start_is_refused_until_the_first_is_over() {
        let starting = Starting::default();
        assert_eq!(starting.phase(), None);
        assert!(!starting.cancel());
        let start = starting.begin().unwrap();
        assert!(starting.begin().is_err());
        start.phase("Backing up your saves").unwrap();
        assert_eq!(starting.phase(), Some("Backing up your saves"));
        assert!(!start.end());
        assert_eq!(starting.phase(), None);
        // One that gave up without saying so.
        drop(starting.begin().unwrap());
        assert!(starting.begin().is_ok());
    }

    #[test]
    fn cancel_reaches_a_start_until_it_ends() {
        let starting = Starting::default();
        let start = starting.begin().unwrap();
        assert!(starting.cancel());
        assert_eq!(start.phase("Starting the game").unwrap_err(), CANCELLED);
        assert!(start.end());
        let next = starting.begin().unwrap();
        assert_eq!(next.phase("Checking the runtime"), Ok(()));
        assert!(!next.end());
    }
}
