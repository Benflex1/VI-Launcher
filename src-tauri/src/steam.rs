//! Runtimes in the user's Steam library.
//!
//! Steam keeps what is not from its store in `shortcuts.vdf`, one file for
//! each account. It replaces a file that it cannot read with an empty one and
//! writes its own copy back while it runs. So the file is changed only while
//! Steam is closed, only when every byte of it was understood, and the one
//! before is kept beside it. Entries that are not ours are written back as
//! they were.

use crate::instance::PLAY;
use crate::storage;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const FILE: &str = "shortcuts.vdf";
const BEFORE: &str = "shortcuts.vdf.before-pierhead";
const MOST: u64 = 16 * 1024 * 1024;
const OPEN: &str = "Steam is open and would undo the change. Close it completely (Steam, then Exit), then try again.";

pub struct Steam {
    /// The folder with one folder for each account.
    accounts: PathBuf,
    /// Tests decide this themselves.
    open: fn() -> bool,
}

/// The pictures of a library entry, as JPEG. An empty one is left out.
#[derive(Default)]
pub struct Art {
    pub portrait: Vec<u8>,
    pub wide: Vec<u8>,
    pub hero: Vec<u8>,
}

/// The Steam of this computer, or why there is nothing to add to. The reason is
/// empty when there is no Steam at all.
pub fn find(home: &Path) -> Result<Steam, &'static str> {
    for folder in [
        ".steam/root",
        ".local/share/Steam",
        ".steam/steam",
        ".steam/debian-installation",
    ] {
        let accounts = home.join(folder).join("userdata");
        if accounts.is_dir() {
            return Ok(Steam { accounts, open });
        }
    }
    let boxed = [
        ".var/app/com.valvesoftware.Steam/.local/share/Steam/userdata",
        "snap/steam/common/.local/share/Steam/userdata",
    ];
    if boxed.iter().any(|folder| home.join(folder).is_dir()) {
        return Err(
            "Your Steam runs in a sandbox (Flatpak or Snap) and cannot start programs outside of it.",
        );
    }
    Err("")
}

/// Whether the user's Steam runs, in a sandbox or not.
fn open() -> bool {
    use std::os::unix::fs::MetadataExt;
    let user = crate::platform::current_uid();
    fs::read_dir("/proc").is_ok_and(|processes| {
        processes.flatten().any(|process| {
            fs::read_to_string(process.path().join("comm")).is_ok_and(|name| name == "steam\n")
                && process.metadata().is_ok_and(|m| m.uid() == user)
        })
    })
}

impl Steam {
    /// The settings folder of the account that was used last.
    fn account(&self) -> Option<PathBuf> {
        fs::read_dir(&self.accounts)
            .ok()?
            .flatten()
            .filter(|entry| entry.file_name().to_str().is_some_and(account_number))
            .filter_map(|entry| {
                let folder = entry.path().join("config");
                let used = fs::metadata(folder.join("localconfig.vdf")).ok()?;
                Some((used.modified().ok()?, folder))
            })
            .max()
            .map(|(_, folder)| folder)
    }

    fn read(folder: &Path) -> Result<Vec<(Vec<u8>, Value)>, String> {
        use std::io::Read;
        let mut bytes = vec![];
        match storage::regular_file(&folder.join(FILE)) {
            Ok(file) => file
                .take(MOST)
                .read_to_end(&mut bytes)
                .map_err(|error| format!("Steam's shortcuts could not be read: {error}"))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(error) => return Err(format!("Steam's shortcuts could not be read: {error}")),
        };
        entries(&bytes).ok_or_else(|| {
            "Steam's shortcuts are in a form that Pierhead does not know. Nothing was changed."
                .into()
        })
    }

    fn write(folder: &Path, list: Vec<(Vec<u8>, Value)>) -> Result<(), String> {
        let list = list
            .into_iter()
            .enumerate()
            .map(|(place, (_, entry))| (place.to_string().into_bytes(), entry))
            .collect();
        let mut bytes = vec![];
        Value::Map(vec![(b"shortcuts".to_vec(), Value::Map(list))]).write(&mut bytes);
        let file = folder.join(FILE);
        let keep = || -> std::io::Result<()> {
            if file.exists() {
                fs::copy(&file, folder.join(BEFORE))?;
            }
            let mut new = tempfile::NamedTempFile::new_in(folder)?;
            new.write_all(&bytes)?;
            new.as_file().sync_all()?;
            if let Ok(before) = fs::metadata(&file) {
                new.as_file().set_permissions(before.permissions())?;
            }
            new.persist(&file)?;
            Ok(())
        };
        keep().map_err(|error| format!("Steam's shortcuts could not be written: {error}"))
    }

    pub fn has(&self, id: &str) -> bool {
        self.account()
            .and_then(|folder| Self::read(&folder).ok())
            .is_some_and(|list| list.iter().any(|(_, entry)| runtime(entry) == Some(id)))
    }

    pub fn add(&self, id: &str, name: &str, program: &Path, art: &Art) -> Result<(), String> {
        let folder = self
            .account()
            .ok_or("Nobody has signed in to Steam on this computer yet.")?;
        if (self.open)() {
            return Err(OPEN.into());
        }
        let mut list = Self::read(&folder)?;
        list.retain(|(_, entry)| runtime(entry) != Some(id));
        let program = quoted(program)?;
        let app = app_id(&program, name);
        let icon = pictures(&folder.join("grid"), app, art)
            .map_err(|error| format!("The pictures for Steam could not be written: {error}"))?;
        list.push((vec![], entry(app, id, name, &program, &icon)));
        Self::write(&folder, list)
    }

    /// Takes a runtime out of the library of every account.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        self.change(|entry| (runtime(entry) != Some(id)).then_some(false))
    }

    /// Follows a launcher that moved, and lets go of runtimes that are gone.
    /// It waits for a time when Steam is closed.
    pub fn refresh(&self, program: &Path, known: impl Fn(&str) -> bool) -> Result<(), String> {
        let program = quoted(program)?;
        let result = self.change(|entry| match runtime(entry).map(&known) {
            None => Some(false),
            Some(false) => None,
            Some(true) => Some(entry.set("Exe", &program)),
        });
        result.or_else(|problem| {
            if problem == OPEN {
                Ok(())
            } else {
                Err(problem)
            }
        })
    }

    /// Goes through the entries of every account. `change` returns `None` for
    /// one that has to go, and whether it changed one that stays.
    fn change(&self, change: impl Fn(&mut Value) -> Option<bool>) -> Result<(), String> {
        for account in fs::read_dir(&self.accounts).into_iter().flatten().flatten() {
            let folder = account.path().join("config");
            if !account.file_name().to_str().is_some_and(account_number)
                || !folder.join(FILE).exists()
            {
                continue;
            }
            let (mut list, mut changed, mut gone) = (Self::read(&folder)?, false, vec![]);
            list.retain_mut(|(_, entry)| match change(entry) {
                Some(new) => {
                    changed |= new;
                    true
                }
                None => {
                    gone.extend(entry.number("appid"));
                    false
                }
            });
            if !changed && gone.is_empty() {
                continue;
            }
            if (self.open)() {
                return Err(OPEN.into());
            }
            Self::write(&folder, list)?;
            for app in gone {
                for picture in names(app) {
                    let _ = fs::remove_file(folder.join("grid").join(picture));
                }
            }
        }
        Ok(())
    }
}

/// `0` is the folder of nobody.
fn account_number(name: &str) -> bool {
    name != "0" && !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit())
}

fn quoted(program: &Path) -> Result<String, String> {
    let program = program
        .to_str()
        .filter(|path| !path.contains(['"', '\0']))
        .ok_or("Steam cannot start Pierhead from this folder. Move it to one with a plain name.")?;
    Ok(format!("\"{program}\""))
}

/// Steam's own number for a shortcut that it did not number itself.
fn app_id(program: &str, name: &str) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(program.as_bytes());
    crc.update(name.as_bytes());
    crc.sum() | 0x8000_0000
}

/// The files of an entry's pictures. The last one is the icon.
fn names(app: u32) -> [String; 4] {
    [
        format!("{app}p.jpg"),
        format!("{app}.jpg"),
        format!("{app}_hero.jpg"),
        format!("{app}_icon.png"),
    ]
}

/// Writes the pictures there are and returns the path of the icon.
fn pictures(folder: &Path, app: u32, art: &Art) -> std::io::Result<String> {
    const ICON: &[u8] = include_bytes!("../icons/icon.png");
    fs::create_dir_all(folder)?;
    let names = names(app);
    for (name, bytes) in names
        .iter()
        .zip([&art.portrait[..], &art.wide, &art.hero, ICON])
    {
        if !bytes.is_empty() {
            fs::write(folder.join(name), bytes)?;
        }
    }
    Ok(folder.join(&names[3]).to_string_lossy().into_owned())
}

fn entry(app: u32, id: &str, name: &str, program: &str, icon: &str) -> Value {
    let text = |value: &str| Value::Text(value.replace('\0', "").into_bytes());
    let number = |value: u32| Value::Fixed(INT, value.to_le_bytes().to_vec());
    let folder = Path::new(program.trim_matches('"'))
        .parent()
        .map(|folder| format!("\"{}\"", folder.display()))
        .unwrap_or_default();
    let fields = [
        ("appid", number(app)),
        ("AppName", text(name)),
        ("Exe", text(program)),
        ("StartDir", text(&folder)),
        ("icon", text(icon)),
        ("ShortcutPath", text("")),
        ("LaunchOptions", text(&format!("{PLAY} {id}"))),
        ("IsHidden", number(0)),
        ("AllowDesktopConfig", number(1)),
        ("AllowOverlay", number(1)),
        ("OpenVR", number(0)),
        ("Devkit", number(0)),
        ("DevkitGameID", text("")),
        ("DevkitOverrideAppID", number(0)),
        ("LastPlayTime", number(0)),
        ("FlatpakAppID", text("")),
        ("tags", Value::Map(vec![])),
    ];
    Value::Map(
        fields
            .into_iter()
            .map(|(key, value)| (key.as_bytes().to_vec(), value))
            .collect(),
    )
}

/// The runtime an entry of ours starts. The user may have added options.
fn runtime(entry: &Value) -> Option<&str> {
    let program = entry.text("Exe")?.trim_matches('"');
    let name = Path::new(program).file_name()?.to_str()?.to_lowercase();
    if !name.contains("pierhead") {
        return None;
    }
    let mut options = entry.text("LaunchOptions")?.split_whitespace();
    options.find(|option| *option == PLAY)?;
    options.next()
}

const MAP: u8 = 0;
const TEXT: u8 = 1;
const INT: u8 = 2;
const END: u8 = 8;

/// A value of Steam's binary format.
#[derive(Clone, Debug, PartialEq)]
enum Value {
    Map(Vec<(Vec<u8>, Value)>),
    Text(Vec<u8>),
    /// A number, with its type.
    Fixed(u8, Vec<u8>),
}

impl Value {
    /// Keys differ in their case between versions of Steam.
    fn get(&self, key: &str) -> Option<&Value> {
        let Self::Map(fields) = self else { return None };
        fields
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key.as_bytes()))
            .map(|(_, value)| value)
    }

    fn text(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Self::Text(text) => std::str::from_utf8(text).ok(),
            _ => None,
        }
    }

    fn number(&self, key: &str) -> Option<u32> {
        match self.get(key)? {
            Self::Fixed(INT, bytes) => Some(u32::from_le_bytes(bytes[..].try_into().ok()?)),
            _ => None,
        }
    }

    /// Sets a text that is there. Returns whether it was another one.
    fn set(&mut self, key: &str, new: &str) -> bool {
        let Self::Map(fields) = self else {
            return false;
        };
        fields.iter_mut().any(|(name, value)| match value {
            Self::Text(text)
                if name.eq_ignore_ascii_case(key.as_bytes()) && text != new.as_bytes() =>
            {
                *text = new.as_bytes().to_vec();
                true
            }
            _ => false,
        })
    }

    /// Without the type and the key, which the map around it writes.
    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Self::Map(fields) => {
                for (key, value) in fields {
                    out.push(match value {
                        Self::Map(_) => MAP,
                        Self::Text(_) => TEXT,
                        Self::Fixed(kind, _) => *kind,
                    });
                    out.extend_from_slice(key);
                    out.push(0);
                    value.write(out);
                }
                out.push(END);
            }
            Self::Text(text) => {
                out.extend_from_slice(text);
                out.push(0);
            }
            Self::Fixed(_, bytes) => out.extend_from_slice(bytes),
        }
    }

    fn read_map(bytes: &mut &[u8], depth: u8) -> Option<Self> {
        let mut fields = vec![];
        loop {
            let kind = *bytes.split_off_first()?;
            if kind == END {
                return Some(Self::Map(fields));
            }
            let key = until_zero(bytes)?;
            let value = match kind {
                MAP if depth < 16 => Self::read_map(bytes, depth + 1)?,
                TEXT => Self::Text(until_zero(bytes)?),
                // Whole and floating-point numbers, pointers and colours; then
                // the long ones.
                2..=4 | 6 => Self::Fixed(kind, bytes.split_off(..4)?.to_vec()),
                7 | 10 => Self::Fixed(kind, bytes.split_off(..8)?.to_vec()),
                _ => return None,
            };
            fields.push((key, value));
        }
    }
}

fn until_zero(bytes: &mut &[u8]) -> Option<Vec<u8>> {
    let end = bytes.iter().position(|byte| *byte == 0)?;
    let text = bytes.split_off(..end)?.to_vec();
    bytes.split_off_first();
    Some(text)
}

/// The entries of the file, when writing them again gives the same bytes.
fn entries(bytes: &[u8]) -> Option<Vec<(Vec<u8>, Value)>> {
    if bytes.is_empty() {
        return Some(vec![]);
    }
    let mut rest = bytes;
    let file = Value::read_map(&mut rest, 0)?;
    let mut again = vec![];
    file.write(&mut again);
    let Value::Map(mut top) = file else {
        return None;
    };
    match (top.pop()?, top.is_empty() && again == bytes) {
        ((key, Value::Map(list)), true) if key == b"shortcuts" => Some(list),
        _ => None,
    }
}

/// Starts this program again without what Steam puts into every program it
/// starts: its overlay, and libraries that are older than the system's.
pub fn step_out() {
    use std::os::unix::process::CommandExt;
    let changes: Vec<_> = ["LD_PRELOAD", "LD_LIBRARY_PATH"]
        .into_iter()
        .filter_map(|key| Some((key, without_steam(&std::env::var(key).ok()?)?)))
        .collect();
    if changes.is_empty() {
        return;
    }
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    let mut command = std::process::Command::new(program);
    command.args(std::env::args_os().skip(1));
    for (key, value) in changes {
        if value.is_empty() {
            command.env_remove(key);
        } else {
            command.env(key, value);
        }
    }
    // It returns only when it failed. Then it goes on as Steam started it.
    let _ = command.exec();
}

/// A list of files without those of Steam, or `None` when it has none.
fn without_steam(list: &str) -> Option<String> {
    let steams = |file: &&str| {
        [
            "gameoverlayrenderer",
            "steam-runtime",
            "/Steam/steamrt",
            "/Steam/ubuntu12_",
        ]
        .iter()
        .any(|part| file.contains(part))
    };
    let files = || list.split([':', ' ']).filter(|file| !file.is_empty());
    files().any(|file| steams(&file)).then(|| {
        files()
            .filter(|file| !steams(file))
            .collect::<Vec<_>>()
            .join(":")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file with one shortcut as Steam writes it, with fields that Pierhead
    /// does not know.
    fn theirs() -> Vec<u8> {
        let mut file = b"\0shortcuts\0\x000\0".to_vec();
        file.extend(b"\x02appid\0\x12\x34\x56\x87\x01appname\0Some \xfcgame\0");
        file.extend(b"\x01exe\0\"/usr/bin/other\"\0\x01LaunchOptions\0--play larpcity\0");
        file.extend(b"\x07Later\0\x01\x02\x03\x04\x05\x06\x07\x08\x03Scale\0\0\0\x80\x3f");
        file.extend(b"\0tags\0\x010\0favorite\0\x08\x08\x08\x08");
        file
    }

    struct Home(tempfile::TempDir);

    impl Home {
        fn new() -> Self {
            let home = Self(tempfile::tempdir().unwrap());
            for (account, age) in [("0", 0), ("111", 500), ("222", 100)] {
                let file = home.config(account).join("localconfig.vdf");
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                let used = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
                fs::File::create(file).unwrap().set_modified(used).unwrap();
            }
            home
        }

        fn config(&self, account: &str) -> PathBuf {
            let steam = self.0.path().join(".local/share/Steam");
            steam.join("userdata").join(account).join("config")
        }

        fn steam(&self, open: fn() -> bool) -> Steam {
            Steam {
                open,
                ..find(self.0.path()).ok().unwrap()
            }
        }
    }

    const PROGRAM: &str = "/opt/my games/Pierhead-1-x86_64.AppImage";

    fn art() -> Art {
        Art {
            portrait: b"portrait".to_vec(),
            ..Art::default()
        }
    }

    #[test]
    fn a_runtime_is_added_and_removed_and_other_entries_stay_as_they_were() {
        let home = Home::new();
        let steam = home.steam(|| false);
        let config = home.config("222");
        let file = config.join(FILE);
        fs::write(&file, theirs()).unwrap();
        assert!(!steam.has("larpcity"), "that one starts another program");

        steam
            .add("larpcity", "LarpCity", Path::new(PROGRAM), &art())
            .unwrap();
        assert!(steam.has("larpcity"));
        assert_eq!(fs::read(config.join(BEFORE)).unwrap(), theirs());
        let written = fs::read(&file).unwrap();
        // Everything up to the end of the first entry is what it was.
        let same = theirs().len() - 2;
        assert_eq!(written[..same], theirs()[..same]);
        let list = entries(&written).unwrap();
        assert_eq!((list.len(), &list[1].0[..]), (2, &b"1"[..]));
        let ours = &list[1].1;
        assert_eq!(ours.text("Exe").unwrap(), format!("\"{PROGRAM}\""));
        assert_eq!(ours.text("StartDir").unwrap(), "\"/opt/my games\"");
        assert_eq!(ours.text("LaunchOptions").unwrap(), "--play larpcity");
        let app = ours.number("appid").unwrap();
        assert!(app >= 0x8000_0000);
        let grid = config.join("grid");
        assert_eq!(
            fs::read(grid.join(format!("{app}p.jpg"))).unwrap(),
            b"portrait"
        );
        assert!(!grid.join(format!("{app}.jpg")).exists());
        assert!(Path::new(ours.text("icon").unwrap()).is_file());

        // Adding it again does not make a second one.
        steam
            .add("larpcity", "LarpCity", Path::new(PROGRAM), &art())
            .unwrap();
        assert_eq!(entries(&fs::read(&file).unwrap()).unwrap().len(), 2);

        steam.remove("larpcity").unwrap();
        assert_eq!(fs::read(&file).unwrap(), theirs());
        assert_eq!(fs::read_dir(grid).unwrap().count(), 0);
        assert!(!home.config("111").join(FILE).exists());
    }

    #[test]
    fn nothing_is_written_while_steam_is_open() {
        let home = Home::new();
        let program = Path::new(PROGRAM);
        let closed = home.steam(|| false);
        closed.add("larpcity", "LarpCity", program, &art()).unwrap();
        let file = home.config("222").join(FILE);
        let before = fs::read(&file).unwrap();
        let open = home.steam(|| true);
        assert_eq!(
            open.add("pengvin", "PengVIn", program, &art()).unwrap_err(),
            OPEN
        );
        assert_eq!(open.remove("larpcity").unwrap_err(), OPEN);
        // Nothing to take out: Steam may stay open.
        open.remove("pengvin").unwrap();
        open.refresh(program, |_| false).unwrap();
        assert_eq!(fs::read(&file).unwrap(), before);
    }

    #[test]
    fn an_entry_follows_the_launcher_and_goes_with_its_runtime() {
        let home = Home::new();
        let steam = home.steam(|| false);
        steam
            .add("larpcity", "LarpCity", Path::new(PROGRAM), &art())
            .unwrap();
        let file = home.config("222").join(FILE);
        let read = || entries(&fs::read(&file).unwrap()).unwrap();
        // The user's own options stay.
        let mut list = read();
        list[0]
            .1
            .set("LaunchOptions", "MANGOHUD=1 %command% --play larpcity");
        Steam::write(file.parent().unwrap(), list).unwrap();
        let moved = Path::new("/new/pierhead");
        steam.refresh(moved, |id| id == "larpcity").unwrap();
        assert_eq!(read()[0].1.text("Exe"), Some("\"/new/pierhead\""));
        assert!(steam.has("larpcity"));
        let before = fs::metadata(&file).unwrap().modified().unwrap();
        steam.refresh(moved, |_| true).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), before);
        steam.refresh(moved, |_| false).unwrap();
        assert!(read().is_empty());
    }

    #[test]
    fn a_file_that_is_not_understood_is_left_alone() {
        let home = Home::new();
        let steam = home.steam(|| false);
        let file = home.config("222").join(FILE);
        let mut cut = theirs();
        cut.pop();
        let mut longer = theirs();
        longer.push(0);
        let mut unknown = theirs();
        unknown.splice(12..12, *b"\x05new\0?");
        for bytes in [cut, longer, unknown, b"text".to_vec()] {
            fs::write(&file, &bytes).unwrap();
            let program = Path::new(PROGRAM);
            assert!(steam.add("larpcity", "LarpCity", program, &art()).is_err());
            assert_eq!(fs::read(&file).unwrap(), bytes);
        }
        assert_eq!(entries(b""), Some(vec![]));
        let deep = [&b"\0shortcuts\0"[..], &b"\0a\0".repeat(100_000)].concat();
        assert_eq!(entries(&deep), None);
    }

    #[test]
    fn only_a_steam_outside_of_a_sandbox_is_used() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(find(home.path()).err(), Some(""));
        let boxed = home
            .path()
            .join(".var/app/com.valvesoftware.Steam/.local/share/Steam/userdata");
        fs::create_dir_all(boxed).unwrap();
        assert!(find(home.path()).err().unwrap().contains("sandbox"));
        fs::create_dir_all(home.path().join(".local/share/Steam/userdata")).unwrap();
        let steam = find(home.path()).ok().unwrap();
        let program = Path::new(PROGRAM);
        let nobody = steam.add("larpcity", "LarpCity", program, &art());
        assert!(nobody.unwrap_err().contains("signed in"));
    }

    #[test]
    fn what_steam_adds_to_the_environment_is_taken_out() {
        let steam = "/home/x/.local/share/Steam";
        assert_eq!(without_steam("/tmp/.mount/usr/lib:/usr/lib"), None);
        assert_eq!(
            without_steam(&format!(
                "{steam}/ubuntu12_32/steam-runtime/pinned_libs_64:/tmp/.mount/usr/lib:{steam}/steamrt64:"
            ))
            .as_deref(),
            Some("/tmp/.mount/usr/lib")
        );
        assert_eq!(
            without_steam(&format!(
                "{steam}/ubuntu12_32/gameoverlayrenderer.so:{steam}/ubuntu12_64/gameoverlayrenderer.so"
            ))
            .as_deref(),
            Some("")
        );
    }
}
