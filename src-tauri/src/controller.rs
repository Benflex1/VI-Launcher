//! Controllers, so that the pages can be used with one.
//!
//! The launcher reads them itself. What the browser engine offers depends on how a
//! distribution built it, and it does not know which controllers Steam has replaced
//! with one of its own. Buttons and axes have the same numbers for every controller
//! that Linux knows (the kernel's Linux Gamepad Specification).
//!
//! Only a window with the focus listens: the devices are closed as soon as the game
//! or another program is in front, so no button reaches both, and nothing here runs.

use serde::Serialize;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const EVENT: &str = "controller";
/// What the kernel says about each input device.
pub const LIST: &str = "/proc/bus/input/devices";
const FOLDER: &str = "/dev/input";

/// How long a direction is held before it repeats, and how often then.
const HOLD: Duration = Duration::from_millis(420);
const REPEAT: Duration = Duration::from_millis(110);
/// The same press from two controllers this close together is one press, which
/// both a controller and Steam's stand-in for it report.
const SAME: Duration = Duration::from_millis(50);

const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const BTN_JOYSTICK: usize = 0x120;
const BTN_SOUTH: u16 = 0x130;
const BTN_EAST: u16 = 0x131;
const BTN_TL: u16 = 0x136;
const BTN_TR: u16 = 0x137;
const BTN_START: u16 = 0x13b;
/// Up, down, left and right follow each other.
const BTN_DPAD_UP: u16 = 0x220;
const BTN_DPAD_RIGHT: u16 = 0x223;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_RY: u16 = 0x04;
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;

/// Steam's own controller, which stands in for the ones it handles.
const STEAMS: (u16, u16) = (0x28de, 0x11ff);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    maker: u16,
    product: u16,
    /// It has the buttons of a gamepad. The axes of a joystick or a wheel can rest
    /// anywhere, so those do not steer the pages.
    gamepad: bool,
    /// Its file in `/dev/input`.
    file: Option<String>,
}

/// The gamepads and joysticks in [`LIST`]. `js*` files need the optional joydev
/// module, so the buttons a device has are what counts.
pub fn devices(list: &str) -> Vec<Device> {
    list.split("\n\n").filter_map(device).collect()
}

fn device(block: &str) -> Option<Device> {
    let line = |start: &str| block.lines().find_map(|line| line.strip_prefix(start));
    // Words are printed most significant first, one per kernel `long`.
    let words: Vec<u64> = line("B: KEY=")?
        .split_whitespace()
        .rev()
        .filter_map(|word| u64::from_str_radix(word, 16).ok())
        .collect();
    let has = |bit: usize| {
        words
            .get(bit / 64)
            .is_some_and(|word| word & (1 << (bit % 64)) != 0)
    };
    let gamepad = has(BTN_SOUTH.into());
    if !gamepad && !has(BTN_JOYSTICK) {
        return None;
    }
    let number = |name: &str| {
        line("I: ")?
            .split_whitespace()
            .find_map(|part| part.strip_prefix(name))
            .and_then(|value| u16::from_str_radix(value, 16).ok())
    };
    Some(Device {
        name: line("N: Name=")?.trim_matches('"').to_owned(),
        maker: number("Vendor=").unwrap_or_default(),
        product: number("Product=").unwrap_or_default(),
        gamepad,
        file: line("H: Handlers=")
            .into_iter()
            .flat_map(str::split_whitespace)
            .find(|name| {
                name.strip_prefix("event").is_some_and(|number| {
                    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
                })
            })
            .map(str::to_owned),
    })
}

/// Which controllers Steam leaves to the programs it starts. The variables are
/// those that SDL knows.
#[derive(Default)]
pub struct Steam {
    ignore: Vec<(u16, u16)>,
    /// All but these, when there are any.
    except: Vec<(u16, u16)>,
    stand_in: bool,
}

impl Steam {
    pub fn new(variables: impl Iterator<Item = (&'static str, String)>) -> Self {
        let mut steam = Self::default();
        for (name, value) in variables {
            match name {
                "SDL_GAMECONTROLLER_IGNORE_DEVICES" => steam.ignore = ids(&value),
                "SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT" => steam.except = ids(&value),
                _ => steam.stand_in = value == "1",
            }
        }
        steam
    }

    fn leaves(&self, device: &Device) -> bool {
        let id = (device.maker, device.product);
        if self.stand_in && id == STEAMS {
            return true;
        }
        !self.ignore.contains(&id) && (self.except.is_empty() || self.except.contains(&id))
    }
}

/// `0x045e/0x028e,0x28de/0x1142`
fn ids(list: &str) -> Vec<(u16, u16)> {
    let number = |text: &str| {
        let text = text.trim().to_ascii_lowercase();
        u16::from_str_radix(text.strip_prefix("0x").unwrap_or(&text), 16).ok()
    };
    list.split(',')
        .filter_map(|id| id.split_once('/'))
        .filter_map(|(maker, product)| Some((number(maker)?, number(product)?)))
        .collect()
}

/// Whose names the buttons have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Family {
    Xbox,
    Playstation,
    Nintendo,
}

impl Family {
    fn of(device: &Device) -> Self {
        match device.maker {
            0x054c => Self::Playstation,
            0x057e => Self::Nintendo,
            _ => Self::Xbox,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Press {
    Up,
    Down,
    Left,
    Right,
    Accept,
    Back,
    PreviousPage,
    NextPage,
    Play,
}

const DIRECTIONS: [Press; 4] = [Press::Up, Press::Down, Press::Left, Press::Right];

/// What the pages get to know.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Signal {
    Press {
        press: Press,
        /// It was not pressed again but is still held.
        held: bool,
        pad: Family,
    },
    /// How far the right stick is down, from -1 to 1, until the next one.
    Scroll { scroll: f32 },
}

/// The state of one controller.
struct Pad {
    family: Family,
    /// Up, down, left and right.
    cross: [bool; 4],
    hat: (f32, f32),
    stick: (f32, f32),
    direction: Option<Press>,
    scroll: f32,
}

impl Pad {
    fn new(family: Family) -> Self {
        Self {
            family,
            cross: [false; 4],
            hat: (0.0, 0.0),
            stick: (0.0, 0.0),
            direction: None,
            scroll: 0.0,
        }
    }

    /// Takes in one event. An axis goes from -1 to 1, a button is 0 or 1.
    fn feed(&mut self, kind: u16, code: u16, value: f32) -> Option<Signal> {
        let down = value > 0.0;
        match (kind, code) {
            (EV_KEY, BTN_DPAD_UP..=BTN_DPAD_RIGHT) => {
                self.cross[usize::from(code - BTN_DPAD_UP)] = down;
            }
            (EV_KEY, _) => {
                let press = self.button(code).filter(|_| down)?;
                return Some(self.press(press));
            }
            (EV_ABS, ABS_HAT0X) => self.hat.0 = value,
            (EV_ABS, ABS_HAT0Y) => self.hat.1 = value,
            (EV_ABS, ABS_X) => self.stick.0 = value,
            (EV_ABS, ABS_Y) => self.stick.1 = value,
            (EV_ABS, ABS_RY) => {
                // A stick that is let go does not come back to the exact middle.
                let far = ((value.abs() - 0.25) / 0.75).max(0.0);
                let scroll = (far * 10.0).round() / 10.0 * value.signum();
                let changed = scroll != self.scroll;
                self.scroll = scroll;
                return changed.then_some(Signal::Scroll { scroll });
            }
            _ => return None,
        }
        let now = self.points();
        let before = std::mem::replace(&mut self.direction, now);
        now.filter(|_| before != now).map(|now| self.press(now))
    }

    fn press(&self, press: Press) -> Signal {
        Signal::Press {
            press,
            held: false,
            pad: self.family,
        }
    }

    fn button(&self, code: u16) -> Option<Press> {
        // Nintendo's A, which accepts, is where others have B.
        let (accept, back) = match self.family {
            Family::Nintendo => (BTN_EAST, BTN_SOUTH),
            _ => (BTN_SOUTH, BTN_EAST),
        };
        match code {
            _ if code == accept => Some(Press::Accept),
            _ if code == back => Some(Press::Back),
            BTN_TL => Some(Press::PreviousPage),
            BTN_TR => Some(Press::NextPage),
            BTN_START => Some(Press::Play),
            _ => None,
        }
    }

    /// Where the cross or the left stick points to.
    fn points(&self) -> Option<Press> {
        if let Some(at) = self.cross.iter().position(|down| *down) {
            return Some(DIRECTIONS[at]);
        }
        // Once it points somewhere, a trembling hand does not end that.
        let far = if self.direction.is_some() { 0.4 } else { 0.6 };
        [(self.hat, 0.5), (self.stick, far)]
            .into_iter()
            .find_map(|((x, y), far)| {
                if x.abs().max(y.abs()) < far {
                    None
                } else if y.abs() >= x.abs() {
                    Some(if y < 0.0 { Press::Up } else { Press::Down })
                } else {
                    Some(if x < 0.0 { Press::Left } else { Press::Right })
                }
            })
    }
}

/// A controller that is read.
struct Open {
    file: File,
    pad: Pad,
    /// The smallest and the largest value of the axes that are used.
    ranges: [(u16, f32, f32); 3],
}

impl Open {
    fn new(folder: &Path, device: &Device) -> Option<Self> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(folder.join(device.file.as_ref()?))
            .ok()?;
        let ranges = [ABS_X, ABS_Y, ABS_RY].map(|axis| {
            let (least, most) = range(&file, axis).unwrap_or((-32768, 32767));
            (axis, least as f32, most as f32)
        });
        Some(Self {
            file,
            pad: Pad::new(Family::of(device)),
            ranges,
        })
    }

    /// What happened since the last time, or `None` when it is gone.
    fn read(&mut self) -> Option<Vec<Signal>> {
        let mut signals = vec![];
        let mut events = [0; EVENT_BYTES * 32];
        loop {
            let length = match self.file.read(&mut events) {
                Ok(0) => return None,
                Ok(length) => length,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    return Some(signals);
                }
                Err(_) => return None,
            };
            for event in events[..length].as_chunks::<EVENT_BYTES>().0 {
                let (kind, code, value) = parsed(event);
                let value = match self.ranges.iter().find(|(axis, ..)| *axis == code) {
                    Some((_, least, most)) if kind == EV_ABS && most > least => {
                        ((value as f32 - least) / (most - least)).mul_add(2.0, -1.0)
                    }
                    _ => value as f32,
                };
                signals.extend(self.pad.feed(kind, code, value));
            }
        }
    }
}

/// `struct input_event`: a time of two longs, then the type, the code and the value.
const EVENT_BYTES: usize = std::mem::size_of::<libc::input_event>();

fn parsed(event: &[u8; EVENT_BYTES]) -> (u16, u16, i32) {
    let [.., a, b, c, d, e, f, g, h] = *event;
    (
        u16::from_ne_bytes([a, b]),
        u16::from_ne_bytes([c, d]),
        i32::from_ne_bytes([e, f, g, h]),
    )
}

fn range(file: &File, axis: u16) -> Option<(i32, i32)> {
    // SAFETY: a struct of plain numbers, for which zeros are valid.
    let mut info: libc::input_absinfo = unsafe { std::mem::zeroed() };
    // EVIOCGABS: reads a struct of this size, type `E`, number 0x40 and the axis.
    let request = (2 << 30)
        | ((std::mem::size_of_val(&info) as libc::c_ulong) << 16)
        | (0x45 << 8)
        | (0x40 + libc::c_ulong::from(axis));
    // SAFETY: the file is open, and the kernel writes the struct whose size is
    // part of the request.
    let result = unsafe { libc::ioctl(file.as_raw_fd(), request, &raw mut info) };
    (result >= 0 && info.maximum > info.minimum).then_some((info.minimum, info.maximum))
}

/// Tells the thread that reads whether it may.
pub struct Gate {
    open: AtomicBool,
    wake: OwnedFd,
}

impl Gate {
    pub fn new() -> std::io::Result<Self> {
        // SAFETY: the call takes no memory; its result is checked and owned here.
        let wake = unsafe {
            let fd = libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK);
            if fd < 0 {
                return Err(std::io::Error::last_os_error());
            }
            OwnedFd::from_raw_fd(fd)
        };
        Ok(Self {
            open: AtomicBool::new(false),
            wake,
        })
    }

    pub fn set(&self, open: bool) {
        if self.open.swap(open, Ordering::AcqRel) != open {
            let one = 1u64.to_ne_bytes();
            // SAFETY: eight bytes of a local array, as an eventfd takes them.
            unsafe { libc::write(self.wake.as_raw_fd(), one.as_ptr().cast(), one.len()) };
        }
    }

    fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }

    /// Reads controllers for as long as the program runs, whenever the gate is open.
    pub fn watch(&self, steam: &Steam, mut say: impl FnMut(Signal)) {
        loop {
            if self.is_open() {
                self.look(Path::new(FOLDER), Path::new(LIST), steam, &mut say);
            } else {
                wait(&[self.wake.as_raw_fd()], None);
                drain(self.wake.as_raw_fd());
            }
        }
    }

    /// Reads the controllers that are there now, until the gate closes or another
    /// one comes.
    fn look(&self, folder: &Path, list: &Path, steam: &Steam, say: &mut impl FnMut(Signal)) {
        let news = changes(folder);
        let list = std::fs::read_to_string(list).unwrap_or_default();
        let mut pads: Vec<Open> = devices(&list)
            .iter()
            .filter(|device| device.gamepad && steam.leaves(device))
            .filter_map(|device| Open::new(folder, device))
            .collect();
        let mut held: Option<(Instant, Signal)> = None;
        let mut last: Option<(Instant, usize, Signal)> = None;
        loop {
            let news_fd = news.as_ref().map_or(-1, AsRawFd::as_raw_fd);
            let mut files = vec![self.wake.as_raw_fd(), news_fd];
            files.extend(pads.iter().map(|open| open.file.as_raw_fd()));
            let ready = wait(
                &files,
                held.map(|(at, _)| at.saturating_duration_since(Instant::now())),
            );
            let changed = ready[1];
            if ready[0] {
                drain(self.wake.as_raw_fd());
            }
            if changed || !self.is_open() {
                if pads.iter().any(|open| open.pad.scroll != 0.0) {
                    say(Signal::Scroll { scroll: 0.0 });
                }
                if changed {
                    // A new one has several files, and its rights come a moment later.
                    std::thread::sleep(Duration::from_millis(250));
                }
                return;
            }
            let mut gone = vec![];
            for (index, open) in pads.iter_mut().enumerate() {
                if !ready[index + 2] {
                    continue;
                }
                let Some(signals) = open.read() else {
                    gone.push(index);
                    continue;
                };
                for signal in signals {
                    let now = Instant::now();
                    let twice = last.is_some_and(|(at, other, said)| {
                        other != index && same(said, signal) && now - at < SAME
                    });
                    last = Some((now, index, signal));
                    if !twice {
                        say(signal);
                    }
                }
            }
            for index in gone.into_iter().rev() {
                pads.remove(index);
            }
            // Only a direction repeats, and only while it is held.
            let points = pads
                .iter()
                .find_map(|open| Some(open.pad.press(open.pad.direction?)));
            held = match (points, held) {
                (None, _) => None,
                (Some(now), Some((at, before))) if same(now, before) => {
                    if at <= Instant::now() {
                        if let Signal::Press { press, pad, .. } = now {
                            say(Signal::Press {
                                press,
                                held: true,
                                pad,
                            });
                        }
                        Some((Instant::now() + REPEAT, now))
                    } else {
                        Some((at, now))
                    }
                }
                (Some(now), _) => Some((Instant::now() + HOLD, now)),
            };
        }
    }
}

fn same(one: Signal, other: Signal) -> bool {
    matches!((one, other), (Signal::Press { press: a, .. }, Signal::Press { press: b, .. }) if a == b)
}

/// Says when a file in the folder is made or gets other rights.
fn changes(folder: &Path) -> Option<File> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    // SAFETY: the results are checked, the path is a valid C string, and the file
    // is owned here.
    unsafe {
        let fd = libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK);
        if fd < 0 {
            return None;
        }
        let file = File::from_raw_fd(fd);
        let watch = libc::inotify_add_watch(fd, path.as_ptr(), libc::IN_CREATE | libc::IN_ATTRIB);
        (watch >= 0).then_some(file)
    }
}

/// Waits until one of the files has something to read, and says which ones do.
fn wait(files: &[RawFd], limit: Option<Duration>) -> Vec<bool> {
    let mut polled: Vec<libc::pollfd> = files
        .iter()
        .map(|&fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        })
        .collect();
    // One more, so that it does not wake up a moment too early.
    let limit = limit.map_or(-1, |limit| limit.as_millis() as libc::c_int + 1);
    // SAFETY: the list is valid for its length.
    let count = unsafe { libc::poll(polled.as_mut_ptr(), polled.len() as libc::nfds_t, limit) };
    polled
        .iter()
        .map(|file| count > 0 && file.revents != 0)
        .collect()
}

fn drain(file: RawFd) {
    let mut bytes = [0u8; 8];
    // SAFETY: at most the length of the local array is written. It does not block.
    unsafe { libc::read(file, bytes.as_mut_ptr().cast(), bytes.len()) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::{Arc, mpsc};

    const XBOX: &str = "I: Bus=0003 Vendor=045e Product=0b12 Version=0507\nN: Name=\"Microsoft Xbox Controller\"\nH: Handlers=kbd event11 js0 \nB: KEY=7fff000000000000 0 0 0 0\n";
    const SWITCH: &str = "I: Bus=0005 Vendor=057e Product=2009 Version=0001\nN: Name=\"Pro Controller\"\nH: Handlers=event12\nB: KEY=7fff000000000000 0 0 0 0\n";
    const STAND_IN: &str = "I: Bus=0003 Vendor=28de Product=11ff Version=0001\nN: Name=\"Microsoft X-Box 360 pad 0\"\nH: Handlers=js1 event13\nB: KEY=7fff000000000000 0 0 0 0\n";
    const KEYBOARD: &str = "I: Bus=0003 Vendor=1532 Product=025e Version=0111\nN: Name=\"A keyboard\"\nH: Handlers=sysrq kbd leds event2\nB: KEY=1000000000007 ff9f207ac14057ff febeffdfffefffff fffffffffffffffe\n";

    fn pressed(signal: Option<Signal>) -> Option<Press> {
        match signal {
            Some(Signal::Press { press, .. }) => Some(press),
            _ => None,
        }
    }

    #[test]
    fn a_controller_is_found_with_its_file() {
        let found = devices(&[KEYBOARD, XBOX, STAND_IN].join("\n"));
        let is: Vec<_> = found
            .iter()
            .map(|device| (device.maker, device.product, device.file.as_deref()))
            .collect();
        assert_eq!(
            is,
            [
                (0x045e, 0x0b12, Some("event11")),
                (0x28de, 0x11ff, Some("event13"))
            ]
        );
    }

    #[test]
    fn a_controller_that_steam_replaced_does_not_count_twice() {
        let all = devices(&[XBOX, STAND_IN].join("\n"));
        let left = |variables: &[(&'static str, &str)]| -> Vec<u16> {
            let steam = Steam::new(variables.iter().map(|(k, v)| (*k, (*v).to_owned())));
            all.iter()
                .filter(|device| steam.leaves(device))
                .map(|device| device.maker)
                .collect()
        };
        assert_eq!(left(&[]), [0x045e, 0x28de]);
        assert_eq!(
            left(&[(
                "SDL_GAMECONTROLLER_IGNORE_DEVICES",
                "0x28DE/0x1142,0x045e/0x0B12"
            )]),
            [0x28de]
        );
        assert_eq!(
            left(&[
                ("SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT", "0x28de/0x1205"),
                ("SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD", "1"),
            ]),
            [0x28de]
        );
    }

    #[test]
    fn the_button_that_accepts_is_where_its_maker_has_it() {
        let mut xbox = Pad::new(Family::Xbox);
        assert_eq!(
            pressed(xbox.feed(EV_KEY, BTN_SOUTH, 1.0)),
            Some(Press::Accept)
        );
        assert_eq!(pressed(xbox.feed(EV_KEY, BTN_SOUTH, 0.0)), None);
        assert_eq!(pressed(xbox.feed(EV_KEY, BTN_EAST, 1.0)), Some(Press::Back));
        let mut nintendo = Pad::new(Family::of(&devices(SWITCH)[0]));
        assert_eq!(
            pressed(nintendo.feed(EV_KEY, BTN_EAST, 1.0)),
            Some(Press::Accept)
        );
        assert_eq!(
            pressed(nintendo.feed(EV_KEY, BTN_SOUTH, 1.0)),
            Some(Press::Back)
        );
    }

    #[test]
    fn a_direction_is_told_once_until_it_changes() {
        let mut pad = Pad::new(Family::Xbox);
        assert_eq!(pressed(pad.feed(EV_ABS, ABS_HAT0Y, 1.0)), Some(Press::Down));
        assert_eq!(pressed(pad.feed(EV_ABS, ABS_HAT0Y, 1.0)), None);
        assert_eq!(pressed(pad.feed(EV_ABS, ABS_HAT0Y, 0.0)), None);
        assert_eq!(
            pressed(pad.feed(EV_KEY, BTN_DPAD_RIGHT, 1.0)),
            Some(Press::Right)
        );
        assert_eq!(pressed(pad.feed(EV_KEY, BTN_DPAD_RIGHT, 0.0)), None);
        // The stick has to go far to start, and back almost to the middle to end.
        assert_eq!(pressed(pad.feed(EV_ABS, ABS_X, -0.5)), None);
        assert_eq!(pressed(pad.feed(EV_ABS, ABS_X, -0.7)), Some(Press::Left));
        assert_eq!(pressed(pad.feed(EV_ABS, ABS_X, -0.45)), None);
        assert_eq!(pressed(pad.feed(EV_ABS, ABS_X, -0.7)), None);
        assert_eq!(pressed(pad.feed(EV_ABS, ABS_Y, -0.9)), Some(Press::Up));
        pad.feed(EV_ABS, ABS_Y, 0.0);
        pad.feed(EV_ABS, ABS_X, 0.0);
        assert_eq!(pad.direction, None);
    }

    #[test]
    fn the_right_stick_scrolls_and_rests_near_the_middle() {
        let mut pad = Pad::new(Family::Xbox);
        assert_eq!(pad.feed(EV_ABS, ABS_RY, 0.2), None);
        assert_eq!(
            pad.feed(EV_ABS, ABS_RY, 1.0),
            Some(Signal::Scroll { scroll: 1.0 })
        );
        assert_eq!(pad.feed(EV_ABS, ABS_RY, 0.99), None);
        let Some(Signal::Scroll { scroll }) = pad.feed(EV_ABS, ABS_RY, -0.1) else {
            panic!("It did not stop");
        };
        assert!(scroll.abs() < f32::EPSILON);
    }

    fn event(kind: u16, code: u16, value: i32) -> Vec<u8> {
        let mut bytes = vec![0; EVENT_BYTES - 8];
        bytes.extend(kind.to_ne_bytes());
        bytes.extend(code.to_ne_bytes());
        bytes.extend(value.to_ne_bytes());
        bytes
    }

    /// A pipe stands in for the file of a controller.
    #[test]
    fn a_controller_is_read_only_while_the_gate_is_open() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("event11");
        let path = std::ffi::CString::new(file.to_str().unwrap()).unwrap();
        // SAFETY: a valid path.
        assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
        let list = folder.path().join("list");
        std::fs::write(&list, XBOX).unwrap();
        // Open for both, so that neither end waits for the other.
        let mut pipe = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&file)
            .unwrap();

        let gate = Arc::new(Gate::new().unwrap());
        gate.set(true);
        let (sender, signals) = mpsc::channel();
        let reader = {
            let (gate, folder) = (gate.clone(), folder.path().to_owned());
            std::thread::spawn(move || {
                gate.look(&folder, &list, &Steam::default(), &mut |signal| {
                    sender.send((Instant::now(), signal)).unwrap();
                });
            })
        };
        let next = || signals.recv_timeout(Duration::from_secs(5)).unwrap();
        let press = |press, held| Signal::Press {
            press,
            held,
            pad: Family::Xbox,
        };
        pipe.write_all(&event(EV_KEY, BTN_SOUTH, 1)).unwrap();
        assert_eq!(next().1, press(Press::Accept, false));
        pipe.write_all(&event(EV_ABS, ABS_Y, 32767)).unwrap();
        let (began, first) = next();
        let (then, second) = next();
        assert_eq!(
            (first, second),
            (press(Press::Down, false), press(Press::Down, true))
        );
        assert!(then - began >= HOLD, "{:?}", then - began);
        pipe.write_all(&event(EV_ABS, ABS_Y, 0)).unwrap();
        pipe.write_all(&event(EV_ABS, ABS_RY, 32767)).unwrap();
        while next().1 != (Signal::Scroll { scroll: 1.0 }) {}
        // Another window comes to the front: the page stops where it is.
        gate.set(false);
        assert_eq!(next().1, Signal::Scroll { scroll: 0.0 });
        reader.join().unwrap();
        pipe.write_all(&event(EV_KEY, BTN_SOUTH, 1)).unwrap();
        assert!(signals.recv_timeout(Duration::from_millis(100)).is_err());
    }
}
