//! What PengVIn says about a run (telemetry `pengvin-v1`, roadmap N05).
//!
//! It prints its log, and with it the shader progress, a count of the real
//! frames and, with frame generation, of all pictures. At the end it names its
//! run record and, if it was asked to keep one, a capture of the last minute.
//! Anything that looks different from what is known here gives no number.

use crate::{storage, telemetry};
use serde::Deserialize;
use std::io::Read;
use std::path::{Path, PathBuf};

const DAY_US: u64 = 24 * 60 * 60 * 1_000_000;
/// Two reports further apart than this had a pause between them.
const LONGEST_US: u64 = 120 * 1_000_000;
/// A report of paced pictures covers about this long.
const PACED_US: std::ops::RangeInclusive<u64> = 4_000_000..=8_000_000;
/// Menus and loading screens draw less than this a frame.
const GAME_DRAWS: u64 = 500;
/// The limits PengVIn itself has for a capture.
const CAPTURE_FILE: u64 = 16 << 20;
const CAPTURE_TEXT: u64 = 24 << 20;
const CAPTURE_MAGIC: &[u8] = b"PVLIGHT1";
const RECORD: u64 = 1 << 20;

/// Reads the output of one run, line by line.
#[derive(Default)]
pub struct Reader {
    counted: Option<Count>,
    paced_at: Option<u64>,
    paced: bool,
    real: Total,
    generated: Total,
    shown: bool,
    record: Option<PathBuf>,
    capture: Option<PathBuf>,
}

#[derive(Clone, Copy)]
struct Count {
    at: u64,
    frame: u64,
    draws: Option<u64>,
}

#[derive(Default)]
struct Total {
    frames: u64,
    time_us: u64,
}

impl Total {
    fn add(&mut self, frames: u64, time_us: u64) {
        self.frames += frames;
        self.time_us += time_us;
    }

    fn fps(&self) -> Option<f64> {
        (self.time_us != 0).then(|| fps(self.frames, self.time_us))
    }
}

fn fps(frames: u64, time_us: u64) -> f64 {
    frames as f64 * 1_000_000.0 / time_us as f64
}

#[derive(Debug, PartialEq)]
pub enum Said {
    /// Shaders are prepared; all of them when both are equal.
    Shaders {
        done: u32,
        total: u32,
    },
    /// The game showed its first picture.
    FirstPicture,
    Report(telemetry::PerfReport),
}

impl Reader {
    pub fn read(&mut self, line: &str) -> Option<Said> {
        if let Some(rest) = line.strip_prefix("shaders: ") {
            let (done, rest) = rest.split_once('/')?;
            let (total, _) = rest.split_once(" (")?;
            let (done, total) = (done.parse().ok()?, total.parse().ok()?);
            return (total != 0 && done <= total).then_some(Said::Shaders { done, total });
        }
        if let Some(path) = line.strip_prefix("run record: ") {
            self.record = named(path, "json");
            return None;
        }
        if let Some(path) = line.strip_prefix("Performance capture: ") {
            self.capture = named(path, "pvlight");
            return None;
        }
        if line.contains("d3d12x PresentX") {
            return self.frames(line);
        }
        if line.contains("s of paced presents") {
            return self.pictures(line);
        }
        None
    }

    /// `frame` counts the real frames since the start, `draws` all draws.
    fn frames(&mut self, line: &str) -> Option<Said> {
        let number = |key| telemetry::field(line, key)?.parse::<u64>().ok();
        let now = Count {
            at: time_of_day(line)?,
            frame: number("frame")?,
            draws: number("draws"),
        };
        let before = self.counted.replace(now);
        let first = !std::mem::replace(&mut self.shown, true);
        let report = before.and_then(|before| {
            let frames = now.frame.checked_sub(before.frame).filter(|n| *n != 0)?;
            let time = since(before.at, now.at).filter(|time| *time <= LONGEST_US)?;
            let draws = now
                .draws
                .zip(before.draws)
                .and_then(|(now, before)| Some(now.checked_sub(before)? / frames));
            if draws.is_none_or(|draws| draws >= GAME_DRAWS) {
                self.real.add(frames, time);
            }
            Some(telemetry::PerfReport {
                draws,
                ..report(fps(frames, time), None)
            })
        });
        match report {
            // The other reports come more often and know the generated ones.
            Some(report) if !self.paced => Some(Said::Report(report)),
            _ => first.then_some(Said::FirstPicture),
        }
    }

    /// `presents` counts the pictures of about five seconds, `generated` the
    /// generated ones among them.
    fn pictures(&mut self, line: &str) -> Option<Said> {
        let number = |key| telemetry::field(line, key)?.parse::<u64>().ok();
        let now = time_of_day(line)?;
        let time = self
            .paced_at
            .replace(now)
            .and_then(|before| since(before, now))
            .filter(|time| PACED_US.contains(time))
            .unwrap_or(5_000_000);
        let generated = number("generated")?;
        let real = number("presents")?.checked_sub(generated)?;
        self.paced = true;
        if generated != 0 {
            self.generated.add(generated, time);
        }
        Some(Said::Report(report(
            fps(real, time),
            Some(fps(generated, time)),
        )))
    }

    /// The game has shown a picture, so it runs.
    pub fn shown(&self) -> bool {
        self.shown
    }

    /// Real and, if there were any, generated frames a second over the whole
    /// session, without menus and loading screens.
    pub fn average(&self) -> Option<(f64, Option<f64>)> {
        Some((self.real.fps()?, self.generated.fps()))
    }

    /// How the run ended, from the record this run named.
    pub fn ended(&self) -> Option<Outcome> {
        ended(self.record.as_deref()?)
    }

    /// The time between the real frames of the last minute, in microseconds.
    pub fn frame_times(&self) -> Option<Vec<u64>> {
        frame_times(self.capture.as_deref()?)
    }
}

fn report(real: f64, generated: Option<f64>) -> telemetry::PerfReport {
    telemetry::PerfReport {
        real_fps: Some(real),
        generated_fps: generated,
        frame_ms: (real > 0.0).then(|| 1000.0 / real),
        ..telemetry::PerfReport::default()
    }
}

/// Microseconds since midnight of a line that starts with
/// `2026-12-22T03:58:38.317117Z`.
fn time_of_day(line: &str) -> Option<u64> {
    let (date, time) = line.split_whitespace().next()?.split_once('T')?;
    if date.len() != 10 {
        return None;
    }
    let (clock, fraction) = time.strip_suffix('Z')?.split_once('.')?;
    let mut parts = clock.split(':').map(|part| part.parse::<u64>().ok());
    let (hours, minutes, seconds) = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() || hours > 23 || minutes > 59 || seconds > 60 || fraction.len() != 6 {
        return None;
    }
    Some(((hours * 60 + minutes) * 60 + seconds) * 1_000_000 + fraction.parse::<u64>().ok()?)
}

fn since(before: u64, now: u64) -> Option<u64> {
    let time = if now >= before {
        now - before
    } else {
        // Midnight, unless the clock was set back a little.
        (now + DAY_US).checked_sub(before)?
    };
    (time != 0).then_some(time)
}

fn named(path: &str, extension: &str) -> Option<PathBuf> {
    let path = PathBuf::from(path.trim_end());
    (path.is_absolute() && path.extension().is_some_and(|found| found == extension)).then_some(path)
}

/// How a run ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The user left the game.
    Left,
    /// Something asked PengVIn to end the game.
    Stopped,
    Failed(Option<String>),
}

#[derive(Deserialize)]
struct Record {
    outcome: String,
    #[serde(default)]
    exit_code: Option<i32>,
    #[serde(default)]
    cause: serde_json::Value,
}

fn ended(path: &Path) -> Option<Outcome> {
    let mut text = vec![];
    storage::regular_file(path)
        .ok()?
        .take(RECORD)
        .read_to_end(&mut text)
        .ok()?;
    let record: Record = serde_json::from_slice(&text).ok()?;
    let cause = match &record.cause {
        serde_json::Value::String(cause) => cause.as_str(),
        serde_json::Value::Object(cause) if cause.contains_key("display") => "display",
        _ => "",
    };
    let reason = match cause {
        "gpu_memory" => Some(
            "The graphics card ran out of the system memory it may use. Close other programs that use it, then try again.",
        ),
        "gpu_memory_rebar_off" => Some(
            "The graphics card ran out of the system memory it may use, because Resizable BAR is off. Turn on Above 4G Decoding and Re-Size BAR (Smart Access Memory) in the BIOS, with CSM off.",
        ),
        "system_memory" => Some(
            "The computer was about to run out of memory, so PengVIn ended the game. Close other programs, then try again.",
        ),
        "display" => Some(
            "The game could not open its window. Set the window system to Auto in PengVIn's settings.",
        ),
        _ => None,
    };
    match record.outcome.as_str() {
        "exited" => Some(Outcome::Left),
        "interrupted" => Some(Outcome::Stopped),
        "device_lost" => Some(Outcome::Failed(Some(
            reason
                .unwrap_or("The graphics card stopped responding, so the game could not go on.")
                .into(),
        ))),
        "killed" => Some(Outcome::Failed(Some(reason.map_or_else(
            || match record.exit_code {
                Some(code) if code > 128 => {
                    format!("The game crashed (signal {}).", code - 128)
                }
                _ => "The game crashed.".into(),
            },
            Into::into,
        )))),
        "failed" => Some(Outcome::Failed(reason.map(Into::into))),
        _ => None,
    }
}

#[derive(Deserialize)]
struct Capture {
    frames: Vec<Frame>,
}

#[derive(Deserialize)]
struct Frame {
    at_us: u64,
}

fn frame_times(path: &Path) -> Option<Vec<u64>> {
    let mut file = storage::regular_file(path).ok()?.take(CAPTURE_FILE);
    let mut head = [0; 12];
    file.read_exact(&mut head).ok()?;
    let length = u64::from(u32::from_le_bytes(head[8..].try_into().ok()?));
    if !head.starts_with(CAPTURE_MAGIC) || length > CAPTURE_TEXT {
        return None;
    }
    let mut text = vec![];
    flate2::read::ZlibDecoder::new(file)
        .take(length + 1)
        .read_to_end(&mut text)
        .ok()?;
    if text.len() as u64 != length {
        return None;
    }
    let capture: Capture = serde_json::from_slice(&text).ok()?;
    let times = capture
        .frames
        .windows(2)
        .map(|pair| pair[1].at_us.checked_sub(pair[0].at_us))
        .collect::<Option<Vec<_>>>()?;
    (!times.is_empty()).then_some(times)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    pub fn frames(clock: &str, frame: u64, draws: u64) -> String {
        format!(
            "2026-12-22T{clock}Z  INFO pengvin_gpu::d3d12x::backend: d3d12x PresentX frame={frame} planes=2 presented=true draws={draws} outside_reaches=0 a8_copies=0 (0.00/f)"
        )
    }

    fn paced(clock: &str, presents: u64, generated: u64) -> String {
        format!(
            "2026-12-22T{clock}Z  INFO pengvin_vk::vk::dlssg: Frame generation: last 5 s of paced presents (gaps between present calls: mean [min, max]) presents={presents} generated={generated} plain=0 squeezed=0 title_waits_ms=\"0.29 [0.03, 1.99] n=9\" not_shown_generated=0 not_shown_real=0"
        )
    }

    /// A capture as PengVIn writes it, with real frames at these times.
    pub fn capture(at_us: &[u64]) -> Vec<u8> {
        let text = serde_json::json!({
            "version": "0.3.1", "frames": at_us.iter().map(|at| serde_json::json!({
                "output": [2560, 1440], "at_us": at, "generated": 0, "confirmed": 0, "timing": null,
            })).collect::<Vec<_>>(), "gpu": [], "samples": [],
        })
        .to_string();
        let mut out = CAPTURE_MAGIC.to_vec();
        out.extend((text.len() as u32).to_le_bytes());
        let mut packed = flate2::write::ZlibEncoder::new(out, flate2::Compression::fast());
        packed.write_all(text.as_bytes()).unwrap();
        packed.finish().unwrap()
    }

    fn fps_of(said: Option<Said>) -> (f64, Option<f64>) {
        match said {
            Some(Said::Report(report)) => (
                (report.real_fps.unwrap() * 10.0).round() / 10.0,
                report.generated_fps.map(|fps| (fps * 10.0).round() / 10.0),
            ),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn real_frames_are_counted_and_menus_do_not_change_the_average() {
        let mut reader = Reader::default();
        assert!(!reader.shown());
        assert_eq!(
            reader.read(&frames("23:59:40.000000", 1, 0)),
            Some(Said::FirstPicture)
        );
        assert!(reader.shown());
        // A loading screen at 100 FPS with ten draws a frame.
        let menu = reader.read(&frames("23:59:45.000000", 501, 5_000));
        assert_eq!(fps_of(menu), (100.0, None));
        assert_eq!(reader.average(), None);
        // The game at 50 and 40 FPS, over midnight.
        let game = reader.read(&frames("23:59:55.000000", 1001, 3_005_000));
        assert_eq!(fps_of(game), (50.0, None));
        let game = reader.read(&frames("00:00:07.500000", 1501, 6_005_000));
        assert_eq!(fps_of(game), (40.0, None));
        let (real, generated) = reader.average().unwrap();
        assert!((real - 1000.0 / 22.5).abs() < 0.001 && generated.is_none());
        // Minutes without a frame are a pause and not a slow game.
        assert_eq!(
            reader.read(&frames("00:09:00.000000", 2001, 9_005_000)),
            None
        );
        assert!((reader.average().unwrap().0 - 1000.0 / 22.5).abs() < 0.001);
    }

    #[test]
    fn generated_frames_are_told_apart() {
        let mut reader = Reader::default();
        assert_eq!(
            fps_of(reader.read(&paced("04:01:49.795980", 456, 0))),
            (91.2, Some(0.0))
        );
        assert_eq!(
            fps_of(reader.read(&paced("04:01:54.795980", 570, 285))),
            (57.0, Some(57.0))
        );
        // These come more often, so the frame count only adds to the average.
        assert_eq!(
            reader.read(&frames("04:01:55.000000", 9000, 1_000_000)),
            Some(Said::FirstPicture)
        );
        assert_eq!(
            reader.read(&frames("04:02:05.000000", 9500, 4_000_000)),
            None
        );
        assert_eq!(reader.average(), Some((50.0, Some(57.0))));
    }

    #[test]
    fn shader_progress_is_read_and_other_lines_say_nothing() {
        let mut reader = Reader::default();
        assert_eq!(
            reader.read("shaders: 2299/16150 (14%), 0 compiled, 2170 cached, 0 failed, 6s"),
            Some(Said::Shaders {
                done: 2299,
                total: 16150
            })
        );
        for line in [
            "shaders: checking shader cache: first uses or stored objects changed",
            "shaders: heavy compiles: 16",
            "shaders: 5/0 (100%), 0 compiled",
            "shaders: 6/5 (120%), 0 compiled",
            "shaders: first uses known 5883, precompiled 5883 (graphics 4420/4420, compute 1463/1463)",
            "2026-12-22T03:58:32.659538Z  INFO pengvin_gpu::d3d12x::queue: PresentX parameters setup=1",
            "d3d12x PresentX frame=500 draws=1",
            "2026-12-22T25:58:32.659538Z d3d12x PresentX frame=500 draws=1",
            "2026-12-22T03:58:32.659538Z d3d12x PresentX frame=many draws=1",
            "2026-12-22T03:58:32.659538Z last 5 s of paced presents presents=5 generated=9",
            "run record: relative.json",
            "Performance capture: /tmp/notes.txt",
        ] {
            assert_eq!(reader.read(line), None, "{line}");
        }
        assert!(!reader.shown());
        assert!(reader.ended().is_none() && reader.frame_times().is_none());
    }

    #[test]
    fn the_run_record_says_how_it_ended() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("20261222-045819-1.json");
        let mut reader = Reader::default();
        reader.read(&format!("run record: {}", path.display()));
        assert_eq!(reader.ended(), None, "it was named but is not there");
        let says = |record: serde_json::Value| {
            fs::write(&path, record.to_string()).unwrap();
            reader.ended()
        };
        assert_eq!(
            says(serde_json::json!({"outcome": "exited", "exit_code": 0, "cause": null})),
            Some(Outcome::Left)
        );
        assert_eq!(
            says(serde_json::json!({"outcome": "interrupted", "exit_code": 130})),
            Some(Outcome::Stopped)
        );
        assert_eq!(
            says(serde_json::json!({"outcome": "killed", "exit_code": 139})),
            Some(Outcome::Failed(Some(
                "The game crashed (signal 11).".into()
            )))
        );
        assert_eq!(
            says(serde_json::json!({"outcome": "failed", "exit_code": 3})),
            Some(Outcome::Failed(None))
        );
        for (cause, part) in [
            (serde_json::json!("gpu_memory_rebar_off"), "Resizable BAR"),
            (serde_json::json!("gpu_memory"), "Close other programs"),
            (serde_json::json!({"display": "wayland"}), "window system"),
            (serde_json::json!("something new"), "stopped responding"),
        ] {
            match says(serde_json::json!({"outcome": "device_lost", "cause": cause})) {
                Some(Outcome::Failed(Some(reason))) => assert!(reason.contains(part), "{reason}"),
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(says(serde_json::json!({"outcome": "something new"})), None);
        assert_eq!(says(serde_json::json!([])), None);
        let link = dir.path().join("link.json");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert_eq!(ended(&link), None);
    }

    #[test]
    fn a_capture_gives_the_time_of_every_frame_or_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("play-20261222-045819-1-0.pvlight");
        let mut reader = Reader::default();
        reader.read(&format!("Performance capture: {}", path.display()));
        let whole = capture(&[1_000, 21_000, 41_000, 121_000]);
        fs::write(&path, &whole).unwrap();
        assert_eq!(reader.frame_times(), Some(vec![20_000, 20_000, 80_000]));
        let mut longer = whole.clone();
        longer[8] = longer[8].wrapping_sub(1);
        let mut huge = whole.clone();
        huge[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        for damaged in [
            &whole[..whole.len() / 2],
            b"PVLIGHT2",
            b"",
            &longer,
            &huge,
            &capture(&[5_000, 1_000]),
            &capture(&[1_000]),
        ] {
            fs::write(&path, damaged).unwrap();
            assert_eq!(reader.frame_times(), None);
        }
    }
}
