//! What a second launcher asks of the one that is open.
//!
//! Only one launcher runs at a time. Another one that is started, from the
//! desktop menu or by a shortcut of a runtime, hands its request over through
//! a socket and ends. When the request was to play, it stays until the session
//! is over, because Steam takes its end for the end of the game.
//!
//! The socket is in the user's private runtime folder. What comes through it
//! can do no more than a click: the page presses its own Play button.

use crate::{App, Engine, engine, storage};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Weak};
use std::time::{Duration, Instant};

pub const PLAY: &str = "--play";
/// The event that makes the page look for what was asked.
pub const EVENT: &str = "asked";
/// How long an open launcher has to answer, and one that starts or ends to
/// be ready or gone.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long a request may take to become a session. The user may have to answer
/// a question first.
const START: Duration = Duration::from_secs(90);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Show,
    /// The runtime with this ID.
    Play(String),
}

impl Request {
    pub fn play(id: Option<String>) -> Result<Self, String> {
        id.filter(|id| storage::id(id))
            .map(Self::Play)
            .ok_or_else(|| format!("{PLAY} needs the ID of a runtime"))
    }

    fn line(&self) -> String {
        match self {
            Self::Show => "show\n".into(),
            Self::Play(id) => format!("play {id}\n"),
        }
    }

    fn parse(line: &str) -> Option<Self> {
        match line.strip_suffix('\n')?.split_once(' ') {
            None if line == "show\n" => Some(Self::Show),
            Some(("play", id)) => Self::play(Some(id.to_owned())).ok(),
            _ => None,
        }
    }
}

/// The socket of the launcher that uses the data in `data`.
fn address(folder: &Path, data: &Path) -> PathBuf {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(data.as_os_str().as_encoded_bytes());
    let name: String = digest[..6].iter().map(|b| format!("{b:02x}")).collect();
    folder.join(format!("pierhead-{name}.sock"))
}

/// Hands `request` to the launcher that is open. False when there is none.
pub fn hand_over(folder: &Path, data: &Path, request: &Request) -> bool {
    let until = Instant::now() + PATIENCE;
    let lock = data.join("instance.lock");
    loop {
        if let Ok(stream) = UnixStream::connect(address(folder, data))
            && ask(stream, request).is_some()
        {
            return true;
        }
        // Without an open launcher nobody holds its lock. One that holds it and
        // does not answer is about to start or to end.
        if !lock.exists() || storage::lock(&lock).is_ok() || Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Returns when the request is done. `None` when nobody took it.
fn ask(mut stream: UnixStream, request: &Request) -> Option<()> {
    stream.set_read_timeout(Some(PATIENCE)).ok()?;
    stream.write_all(request.line().as_bytes()).ok()?;
    let mut answer = [0];
    stream.read_exact(&mut answer).ok()?;
    stream.set_read_timeout(None).ok()?;
    let _ = stream.read_to_end(&mut vec![]);
    Some(())
}

/// Opens the socket. The caller holds the instance lock, so a socket that is
/// there was left by a launcher that is gone.
pub fn listen(folder: &Path, data: &Path) -> std::io::Result<UnixListener> {
    let address = address(folder, data);
    match std::fs::remove_file(&address) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => UnixListener::bind(address),
    }
}

/// Answers other launchers as long as this one runs. `tell` brings the window
/// to the front and has the page look at `Engine::asked`.
pub fn serve(
    listener: &UnixListener,
    app: &Weak<Mutex<Engine>>,
    tell: impl Fn() + Clone + Send + 'static,
) {
    for stream in listener.incoming().flatten() {
        let Some(app) = app.upgrade() else { return };
        let tell = tell.clone();
        std::thread::spawn(move || answer(stream, &app, tell));
    }
}

fn answer(mut stream: UnixStream, app: &App, tell: impl Fn()) -> Option<()> {
    stream.set_read_timeout(Some(PATIENCE)).ok()?;
    let mut line = String::new();
    let limited = Read::take(&stream, 200);
    BufReader::new(limited).read_line(&mut line).ok()?;
    let request = Request::parse(&line)?;
    stream.write_all(b"+").ok()?;
    let Request::Play(id) = request else {
        tell();
        return Some(());
    };
    // A start under way holds the engine; what it starts is seen after it.
    let busy = {
        let mut state = engine(app).ok()?;
        state.asked = Some(id);
        state.active.is_some()
    };
    tell();
    if !busy {
        attend(&stream, app);
    }
    Some(())
}

/// Waits for the session that was asked for, and stops it when the one who
/// asked is gone: that is how Steam and a terminal end a game.
fn attend(stream: &UnixStream, app: &App) -> Option<()> {
    let gone = || {
        stream
            .set_read_timeout(Some(Duration::from_millis(500)))
            .is_err()
            || matches!(Read::read(&mut &*stream, &mut [0]), Ok(0))
    };
    let until = Instant::now() + START;
    let mut session = None;
    loop {
        let gone = gone();
        let mut state = engine(app).ok()?;
        let active = state
            .active
            .as_ref()
            .map(|active| active.summary.id.clone());
        match (&session, active) {
            (None, Some(id)) => session = Some(id),
            (Some(ours), Some(id)) if *ours == id => {}
            (None, None) if Instant::now() < until && !gone => continue,
            _ => return Some(()),
        }
        if gone {
            return state.active.as_mut()?.stop().ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_requests_are_understood() {
        for request in [Request::Show, Request::Play("larpcity".into())] {
            assert_eq!(Request::parse(&request.line()), Some(request));
        }
        for line in [
            "",
            "show",
            "play",
            "play \n",
            "play ../x\n",
            "play a b\n",
            "quit\n",
        ] {
            assert_eq!(Request::parse(line), None, "{line:?}");
        }
        assert!(Request::play(None).is_err());
        assert!(Request::play(Some("--version".into())).is_ok());
        assert!(Request::play(Some("a/b".into())).is_err());
    }

    #[test]
    fn a_request_goes_to_the_open_launcher_and_waits_for_its_end() {
        let root = tempfile::tempdir().unwrap();
        let (folder, data) = (root.path(), root.path().join("data"));
        let request = Request::Play("larpcity".into());
        // Nobody ever started one here.
        assert!(!hand_over(folder, &data, &request));
        std::fs::create_dir(&data).unwrap();
        let _open = storage::lock(&data.join("instance.lock")).unwrap();
        // What a launcher that crashed left behind does not get in the way.
        drop(listen(folder, &data).unwrap());
        let listener = listen(folder, &data).unwrap();
        let other = {
            let (folder, data) = (folder.to_owned(), data.clone());
            std::thread::spawn(move || hand_over(&folder, &data, &request))
        };
        let (mut stream, _) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        assert_eq!(line, "play larpcity\n");
        stream.write_all(b"+").unwrap();
        std::thread::sleep(Duration::from_millis(50));
        assert!(!other.is_finished(), "it stays as long as the game runs");
        drop(stream);
        assert!(other.join().unwrap());
    }

    #[test]
    fn a_launcher_that_ends_meanwhile_is_not_waited_for() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().to_owned();
        let open = storage::lock(&data.join("instance.lock")).unwrap();
        let other = {
            let data = data.clone();
            std::thread::spawn(move || hand_over(&data, &data, &Request::Show))
        };
        std::thread::sleep(Duration::from_millis(150));
        assert!(!other.is_finished());
        drop(open);
        assert!(!other.join().unwrap());
    }
}
