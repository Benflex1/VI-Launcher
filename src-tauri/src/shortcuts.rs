//! Starts a runtime from the desktop menu or from Steam.
//!
//! Both only start the launcher with `--play` and the ID of the runtime. The
//! launcher then does what a click on Play does ([`crate::instance`]).

use crate::instance::PLAY;
use crate::steam::{self, Steam};
use crate::{pengvin, storage};
use std::fs;
use std::path::{Path, PathBuf};

/// Marks the entries that are ours. `install.sh --remove` looks for it too.
const MARK: &str = "X-Pierhead-Runtime=";

pub struct Shortcuts {
    /// `applications` in the user's data folder.
    menu: PathBuf,
    program: PathBuf,
    pub steam: Result<Steam, &'static str>,
}

/// What became of a runtime that has a shortcut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// With this name.
    Here(String),
    /// Its folder is not there now, for example because a disk is not.
    Away,
    Gone,
}

impl Shortcuts {
    /// `program` starts the launcher, also after the next login.
    pub fn new(home: &Path, homes: &pengvin::Homes, program: PathBuf) -> Self {
        Self {
            menu: homes.applications(),
            program,
            steam: steam::find(home),
        }
    }

    fn file(&self, id: &str) -> Result<PathBuf, String> {
        if !storage::id(id) {
            return Err("Unknown runtime".into());
        }
        Ok(self.menu.join(format!("pierhead-{id}.desktop")))
    }

    pub fn in_menu(&self, id: &str) -> bool {
        self.file(id)
            .and_then(|file| fs::read_to_string(file).map_err(|e| e.to_string()))
            .is_ok_and(|entry| entry.lines().any(|line| line == format!("{MARK}{id}")))
    }

    pub fn add_to_menu(&self, id: &str, name: &str) -> Result<(), String> {
        let file = self.file(id)?;
        if file.exists() && !self.in_menu(id) {
            return Err(format!(
                "{} is there already and was not made by Pierhead.",
                file.display()
            ));
        }
        fs::create_dir_all(&self.menu)
            .and_then(|()| storage::write_text(&file, &self.entry(id, name)))
            .map_err(|error| format!("The menu entry could not be written: {error}"))
    }

    pub fn remove_from_menu(&self, id: &str) -> Result<(), String> {
        if !self.in_menu(id) {
            return Ok(());
        }
        fs::remove_file(self.file(id)?)
            .map_err(|error| format!("The menu entry could not be removed: {error}"))
    }

    fn entry(&self, id: &str, name: &str) -> String {
        let program = self.program.to_string_lossy();
        format!(
            "[Desktop Entry]\nType=Application\nName={}\nComment=Play with Pierhead\n\
             Exec={} {PLAY} {id}\nTryExec={}\nIcon=pierhead\nCategories=Game;\nTerminal=false\n\
             StartupWMClass=pierhead\n{MARK}{id}\n",
            text(name),
            quoted(&program),
            text(&program),
        )
    }

    /// Brings the entries up to date: the launcher may have moved, and a
    /// runtime may have another name or be gone.
    pub fn refresh(&self, state: impl Fn(&str) -> State) {
        let Ok(files) = fs::read_dir(&self.menu) else {
            return self.refresh_steam(state);
        };
        for file in files.flatten() {
            let file = file.file_name();
            let id = file.to_str().and_then(|file| {
                let id = file.strip_prefix("pierhead-")?.strip_suffix(".desktop")?;
                self.in_menu(id).then_some(id)
            });
            let Some(id) = id else { continue };
            let result = match state(id) {
                State::Gone => self.remove_from_menu(id),
                State::Away => continue,
                State::Here(name) => {
                    let is = self.file(id).ok().and_then(|f| fs::read_to_string(f).ok());
                    if is.as_deref() == Some(&self.entry(id, &name)) {
                        continue;
                    }
                    self.add_to_menu(id, &name)
                }
            };
            if let Err(problem) = result {
                eprintln!("{problem}");
            }
        }
        self.refresh_steam(state);
    }

    fn refresh_steam(&self, state: impl Fn(&str) -> State) {
        if let Ok(steam) = &self.steam
            && let Err(problem) = steam.refresh(&self.program, |id| state(id) != State::Gone)
        {
            eprintln!("{problem}");
        }
    }

    pub fn add_to_steam(&self, id: &str, name: &str, art: &steam::Art) -> Result<(), String> {
        let steam = self.steam.as_ref().map_err(|&reason| reason)?;
        steam.add(id, name, &self.program, art)
    }
}

/// A value of a desktop entry: one line, with `\` as the escape character.
fn text(value: &str) -> String {
    let line: String = value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    line.trim().replace('\\', r"\\")
}

/// An argument of `Exec`. The quotes have escapes of their own, below those of
/// every value, and `%` starts a field code.
fn quoted(argument: &str) -> String {
    let mut inside = String::new();
    for c in argument.chars() {
        match c {
            '"' | '`' | '$' | '\\' => inside.extend(['\\', c]),
            '%' => inside.push_str("%%"),
            _ => inside.push(c),
        }
    }
    format!("\"{}\"", text(&inside))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shortcuts(home: &Path, program: &str) -> Shortcuts {
        Shortcuts::new(
            home,
            &pengvin::Homes::new(home, |_| None),
            PathBuf::from(program),
        )
    }

    #[test]
    fn a_menu_entry_starts_the_launcher_with_the_runtime() {
        let home = tempfile::tempdir().unwrap();
        let all = shortcuts(home.path(), "/opt/my games/100%/Pier\"head$");
        assert!(!all.in_menu("larpcity"));
        all.add_to_menu("larpcity", "Larp\nCity \\o/").unwrap();
        assert!(all.in_menu("larpcity"));
        let entry = fs::read_to_string(all.menu.join("pierhead-larpcity.desktop")).unwrap();
        assert!(entry.contains("\nName=Larp City \\\\o/\n"), "{entry}");
        assert!(
            entry.contains("\nExec=\"/opt/my games/100%%/Pier\\\\\"head\\\\$\" --play larpcity\n"),
            "{entry}"
        );
        all.remove_from_menu("larpcity").unwrap();
        assert_eq!(fs::read_dir(&all.menu).unwrap().count(), 0);
        assert!(all.add_to_menu("../x", "x").is_err());
    }

    #[test]
    fn a_file_of_somebody_else_is_never_touched() {
        let home = tempfile::tempdir().unwrap();
        let all = shortcuts(home.path(), "/usr/bin/pierhead");
        fs::create_dir_all(&all.menu).unwrap();
        let file = all.menu.join("pierhead-larpcity.desktop");
        fs::write(&file, "[Desktop Entry]\nName=Mine\n").unwrap();
        assert!(all.add_to_menu("larpcity", "LarpCity").is_err());
        all.remove_from_menu("larpcity").unwrap();
        all.refresh(|_| State::Gone);
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "[Desktop Entry]\nName=Mine\n"
        );
    }

    #[test]
    fn entries_follow_the_launcher_and_go_with_their_runtime() {
        let home = tempfile::tempdir().unwrap();
        let before = shortcuts(home.path(), "/old/Pierhead.AppImage");
        before.add_to_menu("larpcity", "LarpCity").unwrap();
        before.add_to_menu("gone", "Gone").unwrap();
        let now = shortcuts(home.path(), "/new/Pierhead.AppImage");
        before.add_to_menu("away", "Away").unwrap();
        now.refresh(|id| match id {
            "larpcity" => State::Here("LarpCity 2".into()),
            "away" => State::Away,
            _ => State::Gone,
        });
        assert!(now.in_menu("away") && !now.in_menu("gone"));
        let entry = fs::read_to_string(now.menu.join("pierhead-larpcity.desktop")).unwrap();
        assert_eq!(entry, now.entry("larpcity", "LarpCity 2"));
        assert!(entry.contains("TryExec=/new/Pierhead.AppImage\n"));
    }
}
