//! An installation of PengVIn that its own installer made (roadmap N01).
//!
//! PengVIn keeps its program in `$XDG_DATA_HOME/PengVIn/current`, a link to the
//! newest build, and its settings in `$XDG_CONFIG_HOME/PengVIn`. The launcher
//! uses all of that where it is and changes none of it: the runtime's folder is
//! PengVIn's data folder, and the launch wrapper lives in the descriptor.
//!
//! The wrapper names the settings profile and the save folder itself, so the
//! game always plays the saves the launcher backs up, whatever profile is
//! picked in PengVIn's own launcher later.

use crate::storage;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

pub const ID: &str = "pengvin";
const NAME: &str = "PengVIn";
const BINARY: &str = "current/pengvin";
/// Starts the provenance of the descriptors written here.
const PROVENANCE: &str = "PengVIn's own installation, used by VI Launcher as it is: ";

/// PengVIn's folders: `<base>/PengVIn` for each XDG base directory.
#[derive(Clone, Debug)]
pub struct Homes {
    data: PathBuf,
    config: PathBuf,
    cache: PathBuf,
    state: PathBuf,
}

impl Homes {
    /// The base directories PengVIn itself would use: a variable counts only
    /// when it is an absolute path.
    pub fn new(home: &Path, variable: impl Fn(&str) -> Option<OsString>) -> Self {
        let base = |name: &str, fallback: &str| {
            variable(name)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .unwrap_or_else(|| home.join(fallback))
        };
        Self {
            data: base("XDG_DATA_HOME", ".local/share"),
            config: base("XDG_CONFIG_HOME", ".config"),
            cache: base("XDG_CACHE_HOME", ".cache"),
            state: base("XDG_STATE_HOME", ".local/state"),
        }
    }

    pub fn of_user(home: &Path) -> Self {
        Self::new(home, |name| std::env::var_os(name))
    }

    /// PengVIn's data folder, which also holds its program.
    pub fn folder(&self) -> PathBuf {
        self.data.join(NAME)
    }

    /// What PengVIn's installer adds to the application menu.
    pub fn menu_entries(&self) -> Vec<PathBuf> {
        let mut files = vec![];
        for name in ["pengvin", "pengvin-title"] {
            files.push(self.data.join(format!("applications/{name}.desktop")));
            for size in ["256x256", "512x512"] {
                files.push(
                    self.data
                        .join(format!("icons/hicolor/{size}/apps/{name}.png")),
                );
            }
        }
        files
    }

    /// Makes a program use these folders.
    pub fn set(&self, command: &mut std::process::Command) {
        command
            .env("XDG_DATA_HOME", &self.data)
            .env("XDG_CONFIG_HOME", &self.config)
            .env("XDG_CACHE_HOME", &self.cache)
            .env("XDG_STATE_HOME", &self.state);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// PengVIn's data folder, without links.
    pub root: PathBuf,
    /// The settings profile picked in PengVIn's launcher.
    profile: Option<String>,
    /// The save folder of that profile, below `root`.
    saves: String,
    homes: [String; 4],
}

/// PengVIn's installation, or why the launcher cannot use it. `None` when
/// there is none.
pub fn find(homes: &Homes) -> Option<Result<Found, String>> {
    let root = std::fs::canonicalize(homes.data.join(NAME)).ok()?;
    let program = std::fs::canonicalize(root.join(BINARY)).ok()?;
    if !program.is_file() || !program.starts_with(root.join("versions")) {
        return None;
    }
    Some(describe(homes, root))
}

/// Why an installation in these folders could not be used, if so. Asked before
/// one is made.
pub fn problem(homes: &Homes) -> Option<String> {
    let folder = homes.folder();
    describe(homes, std::fs::canonicalize(&folder).unwrap_or(folder)).err()
}

fn describe(homes: &Homes, root: PathBuf) -> Result<Found, String> {
    if boxed(homes) {
        return Err(
            "PengVIn runs in a Distrobox on this system, and VI Launcher cannot start it there yet. Start it from the application menu."
                .into(),
        );
    }
    let folder = homes.config.join(NAME);
    let settings: toml::Table = match read(&folder.join("config.toml"))? {
        Some(text) => text.parse().map_err(|_| {
            "PengVIn's settings (config.toml) cannot be read. Open PengVIn once to repair them."
        })?,
        None => toml::Table::new(),
    };
    let profiles = settings.get("profile").and_then(toml::Value::as_table);
    // PengVIn ignores a picked profile that does not exist any more.
    let profile = read(&folder.join("gui.json"))?
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|picked| picked["profile"].as_str().map(str::to_owned))
        .filter(|name| profiles.is_some_and(|profiles| profiles.contains_key(name)));
    if let Some(name) = &profile
        && !storage::id(&format!("{ID}-{name}"))
    {
        return Err(format!(
            "The PengVIn profile {name:?} has a name VI Launcher cannot use for backups."
        ));
    }
    let saves_of = |table: &toml::Table| {
        let saves = table.get("paths")?.as_table()?.get("saves")?.as_str()?;
        Some(PathBuf::from(saves))
    };
    let saves = profile
        .as_ref()
        .and_then(|name| saves_of(profiles?.get(name)?.as_table()?))
        .or_else(|| saves_of(&settings));
    let saves = match saves {
        None => "saves".to_owned(),
        Some(path) => below(homes, &root, &path).ok_or_else(|| {
            format!(
                "PengVIn keeps its saves in {}, outside its own folder, where VI Launcher cannot back them up.",
                path.display()
            )
        })?,
    };
    let text = |path: &Path| {
        path.to_str()
            .filter(|text| !text.contains(char::is_control))
            .map(str::to_owned)
            .ok_or("PengVIn is in a folder whose name VI Launcher cannot use.")
    };
    Ok(Found {
        homes: [
            text(&homes.data)?,
            text(&homes.config)?,
            text(&homes.cache)?,
            text(&homes.state)?,
        ],
        root,
        profile,
        saves,
    })
}

/// The game folder set in PengVIn, which may write `~` for the home folder.
pub fn game(homes: &Homes, home: &Path) -> Option<PathBuf> {
    let text = read(&homes.config.join(NAME).join("config.toml")).ok()??;
    let settings: toml::Table = text.parse().ok()?;
    let game = Path::new(settings.get("game")?.as_str()?);
    let game = match game.strip_prefix("~") {
        Ok(rest) => home.join(rest),
        Err(_) => game.to_path_buf(),
    };
    game.is_absolute().then_some(game)
}

/// Whether PengVIn runs in the Distrobox its installer makes on systems without
/// build tools, such as SteamOS. Its menu entry says so.
fn boxed(homes: &Homes) -> bool {
    std::fs::read_to_string(homes.data.join("applications/pengvin.desktop")).is_ok_and(|entry| {
        entry
            .lines()
            .any(|line| line.starts_with("Exec=") && line.contains("distrobox"))
    })
}

/// A settings file of PengVIn. A missing one is normal.
fn read(path: &Path) -> Result<Option<String>, String> {
    match std::fs::metadata(path) {
        Ok(found) if found.is_file() && found.len() <= 1024 * 1024 => std::fs::read_to_string(path)
            .map(Some)
            .map_err(|error| format!("{} cannot be read: {error}", path.display())),
        Ok(_) => Err(format!("{} cannot be read.", path.display())),
        Err(_) => Ok(None),
    }
}

/// `path` relative to PengVIn's data folder, when it names a folder in it.
fn below(homes: &Homes, root: &Path, path: &Path) -> Option<String> {
    let inside = path
        .strip_prefix(root)
        .or_else(|_| path.strip_prefix(homes.data.join(NAME)))
        .ok()?;
    let plain = inside
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    let inside = inside.to_str()?;
    (plain && !inside.is_empty() && !inside.contains(char::is_control)).then(|| inside.to_owned())
}

/// Whether a descriptor with this provenance was written here.
pub fn ours(provenance: &str) -> bool {
    provenance.starts_with(PROVENANCE)
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn wrapper(found: &Found) -> String {
    let [data, config, cache, state] = &found.homes;
    WRAPPER
        .replace("@DATA@", &quoted(data))
        .replace("@CONFIG@", &quoted(config))
        .replace("@CACHE@", &quoted(cache))
        .replace("@STATE@", &quoted(state))
        .replace("@SAVES@", &quoted(&found.saves))
        .replace(
            "@PROFILE@",
            &quoted(found.profile.as_deref().unwrap_or("default")),
        )
}

pub fn descriptor(found: &Found) -> Value {
    json!({
        "version": 2,
        "id": ID,
        "family": "Cnf",
        "platform": "native-linux",
        "name": match &found.profile {
            Some(profile) => format!("{NAME} ({profile})"),
            None => NAME.to_owned(),
        },
        "revision": "native Linux",
        "provenance": format!("{PROVENANCE}{}", found.root.display()),
        "wrapper": "vi-launch.sh",
        "wrapperHash": "",
        "wrapperScript": wrapper(found),
        "launchRoot": "environment",
        "binary": BINARY,
        "binaryHash": "",
        "cacheRoot": "",
        "cacheCompatibility": "PengVIn's own folder",
        "profile": match &found.profile {
            Some(profile) => format!("{ID}-{profile}"),
            None => ID.to_owned(),
        },
        "savePath": found.saves,
        "saveLayout": { "namespace": "7952987A/saves", "versioning": "numbered" },
        "modes": [{
            "id": "default",
            "output": "Set in PengVIn",
            "internal": "Set by PengVIn",
            "upscaler": "Set in PengVIn",
            "quality": "Set in PengVIn",
            "frameGeneration": "Set in PengVIn"
        }],
        "presets": { "Recommended": "default" },
        "options": [{
            "id": "network",
            "label": "Network access",
            "description": "Blocked runs the game without network. The game does not need it to play.",
            "env": "RUNTIME_NETWORK",
            "default": "blocked",
            "values": { "blocked": "Blocked", "allowed": "Allowed" },
            "advanced": false
        }],
        "optionGroups": [{ "id": "network", "label": "Network", "options": ["network"] }],
        "requires": ["systemd", "bubblewrap", "gpu"],
        "telemetry": ["pengvin-v1"],
        "detailedTiming": true,
        "mods": { "formats": ["so"], "stateDir": ".pengvin" },
        "marker": null,
        "rayTracing": null,
        "shaderSet": null,
        "recording": null,
        "benchmark": null,
        "shaderPreparation": null,
        "launchProfile": "generic",
        "gameDirArg": { "position": 2 }
    })
}

const WRAPPER: &str = r#"#!/usr/bin/env bash
# Written by VI Launcher, which keeps it: nothing is added to PengVIn's folder.
# Called as: vi-launch.sh <mode> <game folder>
set -euo pipefail
root="${VI_INSTALLATION_ROOT:?VI Launcher did not name the installation}"
export XDG_DATA_HOME=@DATA@
export XDG_CONFIG_HOME=@CONFIG@
export XDG_CACHE_HOME=@CACHE@
export XDG_STATE_HOME=@STATE@
profile=@PROFILE@
saves="$root"/@SAVES@
run="${XDG_RUNTIME_DIR:?There is no XDG_RUNTIME_DIR}"

# The folder that holds the game files, at or below the one from Settings.
game=""
for candidate in "${2:-}" "${2:-}/game" "${2:-}/GTA6-Build" "${2:-}/GTA6-Build/game"; do
    if [[ -n "${2:-}" && -f "$candidate/game_scarlett_master.exe" ]]; then
        game="$candidate"
        break
    fi
done
if [[ -z "$game" ]]; then
    echo "game_scarlett_master.exe was not found in ${2:-the game folder}. Choose the folder that holds the game files in Settings." >&2
    exit 1
fi

# PengVIn gives the game a systemd scope of its own when it reaches the session
# bus. The launcher's Stop and memory watch would not find it there, so this
# makes the scope, and the bus and everything else in the runtime directory is
# hidden, except what shows the picture and plays the sound.
cage=(bwrap --dev-bind / / --die-with-parent --tmpfs "$run" --unsetenv DBUS_SESSION_BUS_ADDRESS)
for shared in "$run"/wayland-* "$run"/gamescope-* "$run"/pipewire-* "$run"/pulse "${XAUTHORITY:-}"; do
    if [[ "$shared" == "$run"/* && -e "$shared" ]]; then
        cage+=(--bind "$shared" "$shared")
    fi
done

if [[ "${VI_SESSION:-}" == modded ]]; then
    # VI Launcher names this mod profile's own folders and the prepared mods.
    mod_folder() {
        local i kind source
        for ((i = 0; i < ${VI_MOD_STATE_COUNT:-0}; i++)); do
            kind="VI_MOD_STATE_${i}_KIND"
            source="VI_MOD_STATE_${i}_SOURCE"
            if [[ "${!kind:-}" == "$1" && -n "${!source:-}" ]]; then
                printf '%s\n' "${!source}"
                return
            fi
        done
        echo "VI Launcher did not name the modded $1 folder." >&2
        return 1
    }
    mods="${VI_MOD_DEPLOYMENT:?VI Launcher did not name the prepared mods}"
    saves="$(mod_folder saves)"
    config="$(mod_folder config)"
    mod_data="$(mod_folder mod-data)"
    # The settings start as a copy of PengVIn's, and again when this copy does
    # not know the profile.
    theirs="$XDG_CONFIG_HOME/PengVIn/config.toml"
    mine="$config/PengVIn/config.toml"
    mkdir -p -- "$config/PengVIn"
    if [[ -f "$theirs" ]] && { [[ ! -f "$mine" ]] ||
        { [[ "$profile" != default ]] && ! grep -qF -- "[profile.$profile" "$mine"; }; }; then
        cp -- "$theirs" "$mine"
    fi
    export XDG_CONFIG_HOME="$config"
    # The launcher's mod profile decides what is on: everything it prepared.
    {
        echo "[enabled]"
        for package in "$mods"/*/; do
            name="$(basename -- "$package")"
            if [[ "$name" =~ ^[A-Za-z0-9_-]+$ ]]; then echo "$name = true"; fi
        done
    } >"$mod_data/state.toml.new"
    mv -f -- "$mod_data/state.toml.new" "$mod_data/state.toml"
    cage+=(--bind "$mod_data" "$mods/.pengvin")
else
    # Mods off on Play means no mods at all, also not PengVIn's own.
    mods="$run/no-mods"
    cage+=(--dir "$mods")
fi

if [[ "${RUNTIME_NETWORK:-blocked}" == allowed ]]; then
    echo "VI_NETWORK allowed" >&2
elif bwrap --dev-bind / / --unshare-net -- true 2>/dev/null; then
    cage+=(--unshare-net)
    echo "VI_NETWORK blocked" >&2
else
    echo "VI_NETWORK open no-namespace" >&2
    echo "warning: bubblewrap cannot make a network namespace on this system, so the game has network access." >&2
fi

# PengVIn's own limit would come with its own scope. This one leaves 4 GiB for
# the desktop.
limit="$(awk '/^MemTotal:/ { kib = $2 - 4 * 1024 * 1024; print (kib > 2097152 ? kib : 2097152) }' /proc/meminfo)"

# Diagnostic Play: PengVIn keeps the time of every frame of the last minute.
timing=()
if [[ "${VI_DIAGNOSTIC_TIMING:-}" == 1 ]]; then
    timing=(--set run.performance_history=true)
fi

code=0
systemd-run --user --scope --collect --quiet -p "MemoryMax=${limit}K" -- \
    "${cage[@]}" -- "$root/current/pengvin" run --profile "$profile" --game "$game" \
    --set "paths.saves=$saves" --set "title.mods=$mods" "${timing[@]}" || code=$?
case "$code" in
    12 | 20 | 30 | 40)
        echo "PengVIn has to finish its own setup first. Open PengVIn once from the application menu, then press Play again." >&2
        ;;
    14) echo "PengVIn is already running. Close it, then press Play again." >&2 ;;
esac
exit "$code"
"#;

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::fs;
    use std::os::unix::fs::symlink;

    pub use crate::tools::tests::program as executable;

    /// What PengVIn's installer leaves below `home`.
    pub fn install(home: &Path, build: &str) -> Homes {
        let data = home.join(".local/share/PengVIn");
        executable(
            &data.join("versions").join(build).join("pengvin"),
            &format!("#!/bin/sh\necho {build}\n"),
        );
        let _ = fs::remove_file(data.join("current"));
        symlink(Path::new("versions").join(build), data.join("current")).unwrap();
        fs::create_dir_all(home.join(".config/PengVIn")).unwrap();
        Homes::new(home, |_| None)
    }

    fn configure(home: &Path, config: &str, picked: Option<&str>) {
        let folder = home.join(".config/PengVIn");
        fs::write(folder.join("config.toml"), config).unwrap();
        fs::write(
            folder.join("gui.json"),
            json!({ "theme": "dark", "profile": picked }).to_string(),
        )
        .unwrap();
    }

    #[test]
    fn an_installation_is_found_where_its_installer_puts_it() {
        let home = tempfile::tempdir().unwrap();
        let homes = Homes::new(home.path(), |_| None);
        assert!(find(&homes).is_none());
        // Settings or saves left behind are not an installation.
        fs::create_dir_all(home.path().join(".local/share/PengVIn/saves")).unwrap();
        assert!(find(&homes).is_none());

        let homes = install(home.path(), "0123456789ab-cafe0123");
        let found = find(&homes).unwrap().unwrap();
        assert!(found.root.ends_with(".local/share/PengVIn"));
        assert_eq!((found.profile, found.saves.as_str()), (None, "saves"));

        // `current` must lead to one of its builds.
        let data = home.path().join(".local/share/PengVIn");
        fs::remove_file(data.join("current")).unwrap();
        symlink("/usr/bin", data.join("current")).unwrap();
        assert!(find(&homes).is_none());
    }

    #[test]
    fn base_directories_follow_the_environment_like_pengvin() {
        let homes = Homes::new(Path::new("/home/p"), |name| match name {
            "XDG_DATA_HOME" => Some("/big/data".into()),
            "XDG_CONFIG_HOME" => Some("relative".into()),
            _ => None,
        });
        assert_eq!(homes.data, Path::new("/big/data"));
        assert_eq!(homes.config, Path::new("/home/p/.config"));
    }

    /// The saves the game plays are the ones that are backed up.
    #[test]
    fn the_save_folder_is_the_one_of_the_picked_profile() {
        let home = tempfile::tempdir().unwrap();
        let homes = install(home.path(), "a-1");
        let data = home.path().join(".local/share/PengVIn");
        let config = format!(
            "game = \"/g\"\n[display]\nfullscreen = true\n[profile.night.paths]\nsaves = \"{}\"\n[profile.plain.display]\nhud = true\n",
            data.join("profiles/night/saves").display()
        );
        for (picked, profile, saves, id) in [
            (None, None, "saves", "pengvin"),
            (
                Some("night"),
                Some("night"),
                "profiles/night/saves",
                "pengvin-night",
            ),
            (Some("plain"), Some("plain"), "saves", "pengvin-plain"),
            // It does not exist any more, so PengVIn does not use it either.
            (Some("gone"), None, "saves", "pengvin"),
        ] {
            configure(home.path(), &config, picked);
            let found = find(&homes).unwrap().unwrap();
            assert_eq!(found.profile.as_deref(), profile);
            assert_eq!(found.saves, saves);
            let descriptor = descriptor(&found);
            assert_eq!(descriptor["profile"], id);
            assert_eq!(descriptor["savePath"], saves);
        }
    }

    #[test]
    fn saves_that_cannot_be_backed_up_are_not_used() {
        let home = tempfile::tempdir().unwrap();
        let homes = install(home.path(), "a-1");
        let data = home.path().join(".local/share/PengVIn");
        for saves in [
            "/mnt/nas/saves".to_owned(),
            data.join("../elsewhere").display().to_string(),
            data.display().to_string(),
        ] {
            configure(
                home.path(),
                &format!("[paths]\nsaves = \"{saves}\"\n"),
                None,
            );
            let reason = find(&homes).unwrap().unwrap_err();
            assert!(reason.contains("cannot back them up"), "{reason}");
        }
        configure(home.path(), "[paths\n", None);
        assert!(find(&homes).unwrap().unwrap_err().contains("config.toml"));
    }

    #[test]
    fn one_that_runs_in_a_distrobox_is_not_offered() {
        let home = tempfile::tempdir().unwrap();
        let homes = install(home.path(), "a-1");
        let menu = home.path().join(".local/share/applications");
        fs::create_dir_all(&menu).unwrap();
        let entry = |exec: &str| {
            let text = format!("[Desktop Entry]\nName=PengVIn\nExec={exec} gui\n");
            fs::write(menu.join("pengvin.desktop"), text).unwrap();
            find(&homes).unwrap()
        };
        assert!(entry("/home/p/.local/share/PengVIn/current/pengvin").is_ok());
        let problem = entry("distrobox enter -n pengvin -- /home/p/PengVIn/current/pengvin");
        assert!(problem.unwrap_err().contains("Distrobox"));
    }

    #[test]
    fn the_descriptor_is_valid_and_names_nothing_outside_the_folder() {
        let home = tempfile::tempdir().unwrap();
        let found = find(&install(home.path(), "a-1")).unwrap().unwrap();
        let bytes = serde_json::to_vec(&descriptor(&found)).unwrap();
        let mut adapter: crate::adapters::Adapter = serde_json::from_slice(&bytes).unwrap();
        adapter.normalize();
        crate::adapters::validate_user_descriptor(&adapter).unwrap();
        assert!(storage::id(&adapter.id) && storage::id(&adapter.profile));
        assert!(adapter.platform.native() && adapter.receives_saves());
        assert!(ours(&adapter.provenance));
        assert_eq!(adapter.cache_status(&found.root), "Kept by the runtime");
    }

    /// What one launch said and which arguments each program was given last.
    struct Launch {
        said: String,
        scope: Vec<String>,
        cage: Vec<String>,
        pengvin: Vec<String>,
    }

    /// Runs the wrapper with stand-ins for bubblewrap, systemd and PengVIn.
    fn launch(home: &Path, homes: &Homes, session: &[(&str, &str)]) -> Launch {
        let found = find(homes).unwrap().unwrap();
        let bin = home.join("bin");
        // Each notes its own options and runs what follows `--`.
        for tool in ["systemd-run", "bwrap"] {
            executable(
                &bin.join(tool),
                "#!/bin/bash\nlog=\"$LOG.${0##*/}\"\n: >\"$log\"\nwhile [[ $1 != -- ]]; do printf '%s\\n' \"$1\" >>\"$log\"; shift; done\nshift\nexec \"$@\"\n",
            );
        }
        executable(
            &found.root.join("current/pengvin"),
            "#!/bin/bash\nprintf '%s\\n' \"$@\" \"config=$XDG_CONFIG_HOME\" \"data=$XDG_DATA_HOME\" >\"$LOG.pengvin\"\nexit \"${CODE:-0}\"\n",
        );
        let game = home.join("My 'Games'/GTA6-Build");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join("game_scarlett_master.exe"), b"").unwrap();
        let run = home.join("run");
        fs::create_dir_all(run.join("pulse")).unwrap();
        for file in ["wayland-0", "bus", "xauth_1"] {
            fs::write(run.join(file), b"").unwrap();
        }
        let log = home.join("log");
        let script = home.join("wrapper.sh");
        fs::write(&script, wrapper(&found)).unwrap();
        let output = std::process::Command::new("bash")
            .arg(&script)
            .arg("default")
            .arg(home.join("My 'Games'"))
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("HOME", home)
            .env("LOG", &log)
            .env("XDG_RUNTIME_DIR", &run)
            .env("XAUTHORITY", run.join("xauth_1"))
            .env("VI_INSTALLATION_ROOT", &found.root)
            .envs(session.iter().copied())
            .output()
            .unwrap();
        let args = |program: &str| {
            fs::read_to_string(home.join(format!("log.{program}")))
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect()
        };
        Launch {
            said: String::from_utf8_lossy(&output.stderr).into_owned(),
            scope: args("systemd-run"),
            cage: args("bwrap"),
            pengvin: args("pengvin"),
        }
    }

    fn after<'a>(args: &'a [String], option: &str) -> Vec<&'a str> {
        args.windows(2)
            .filter(|pair| pair[0] == option)
            .map(|pair| pair[1].as_str())
            .collect()
    }

    #[test]
    fn play_names_the_profile_the_saves_and_no_mods() {
        // A quote and a space in every folder name.
        let outer = tempfile::tempdir().unwrap();
        let home = outer.path().join("O'Neil's home");
        fs::create_dir(&home).unwrap();
        let home = fs::canonicalize(home).unwrap();
        let homes = install(&home, "a-1");
        let data = home.join(".local/share/PengVIn");
        configure(
            &home,
            &format!(
                "[profile.night.paths]\nsaves = \"{}\"\n",
                data.join("profiles/night/saves").display()
            ),
            Some("night"),
        );
        let Launch {
            said,
            scope,
            cage,
            pengvin,
        } = launch(&home, &homes, &[]);
        let run = home.join("run");
        let expected = |name: &str| run.join(name).display().to_string();

        assert_eq!(pengvin[0], "run");
        assert_eq!(after(&pengvin, "--profile"), ["night"]);
        assert_eq!(
            after(&pengvin, "--game"),
            [home.join("My 'Games'/GTA6-Build").to_str().unwrap()]
        );
        assert_eq!(
            after(&pengvin, "--set"),
            [
                format!(
                    "paths.saves={}",
                    data.join("profiles/night/saves").display()
                ),
                format!("title.mods={}", expected("no-mods")),
            ]
        );
        assert!(pengvin.contains(&format!("data={}", home.join(".local/share").display())));

        // One scope, made here, with the bus out of PengVIn's reach.
        assert!(scope.iter().any(|arg| arg == "--scope"));
        assert!(scope.iter().any(|arg| arg.starts_with("MemoryMax=")));
        assert_eq!(after(&cage, "--tmpfs"), [run.to_str().unwrap()]);
        assert_eq!(after(&cage, "--unsetenv"), ["DBUS_SESSION_BUS_ADDRESS"]);
        assert_eq!(
            after(&cage, "--bind"),
            [
                expected("wayland-0"),
                expected("pulse"),
                expected("xauth_1")
            ]
        );
        assert!(cage.iter().any(|arg| arg == "--unshare-net"));
        assert!(said.contains("VI_NETWORK blocked"), "{said}");
        // PengVIn's folder is as its installer left it.
        let mut left: Vec<_> = fs::read_dir(&data)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["current", "versions"]);

        let open = launch(&home, &homes, &[("RUNTIME_NETWORK", "allowed")]);
        assert!(!open.cage.iter().any(|arg| arg == "--unshare-net"));
        assert!(open.said.contains("VI_NETWORK allowed"), "{}", open.said);
        let timed = launch(&home, &homes, &[("VI_DIAGNOSTIC_TIMING", "1")]);
        assert_eq!(
            after(&timed.pengvin, "--set").last().copied(),
            Some("run.performance_history=true")
        );
        let unready = launch(&home, &homes, &[("CODE", "20")]);
        assert!(
            unready.said.contains("Open PengVIn once"),
            "{}",
            unready.said
        );
    }

    #[test]
    fn modded_play_uses_the_launchers_folders() {
        let home = tempfile::tempdir().unwrap();
        let home = fs::canonicalize(home.path()).unwrap();
        let homes = install(&home, "a-1");
        configure(
            &home,
            "[profile.night.display]\nhud = true\n",
            Some("night"),
        );
        let mods = home.join("deployment");
        for folder in [".pengvin", "wear", "bad name"] {
            fs::create_dir_all(mods.join(folder)).unwrap();
        }
        let mut session: BTreeMap<String, String> = BTreeMap::from([
            ("VI_SESSION".into(), "modded".into()),
            ("VI_MOD_DEPLOYMENT".into(), mods.display().to_string()),
            ("VI_MOD_STATE_COUNT".into(), "3".into()),
        ]);
        for (index, kind) in ["saves", "config", "mod-data"].iter().enumerate() {
            let folder = home.join("modded").join(kind);
            fs::create_dir_all(&folder).unwrap();
            session.insert(format!("VI_MOD_STATE_{index}_KIND"), (*kind).into());
            session.insert(
                format!("VI_MOD_STATE_{index}_SOURCE"),
                folder.display().to_string(),
            );
        }
        let session: Vec<(&str, &str)> = session
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        // An older copy of the settings does not know the profile.
        let copy = home.join("modded/config/PengVIn/config.toml");
        fs::create_dir_all(copy.parent().unwrap()).unwrap();
        fs::write(&copy, "[display]\n").unwrap();

        let Launch { cage, pengvin, .. } = launch(&home, &homes, &session);
        let modded = |name: &str| home.join("modded").join(name).display().to_string();
        assert_eq!(
            after(&pengvin, "--set"),
            [
                format!("paths.saves={}", modded("saves")),
                format!("title.mods={}", mods.display()),
            ]
        );
        assert!(pengvin.contains(&format!("config={}", modded("config"))));
        assert!(fs::read_to_string(&copy).unwrap().contains("night"));
        assert_eq!(
            fs::read_to_string(home.join("modded/mod-data/state.toml")).unwrap(),
            "[enabled]\nwear = true\n"
        );
        assert!(
            cage.windows(3).any(|args| args
                == [
                    "--bind",
                    &modded("mod-data"),
                    &format!("{}/.pengvin", mods.display())
                ]),
            "{cage:?}"
        );
        // Changes made in the modded game stay.
        fs::write(&copy, "[profile.night.display]\nhud = false\n").unwrap();
        launch(&home, &homes, &session);
        assert!(fs::read_to_string(&copy).unwrap().contains("false"));
    }
}
