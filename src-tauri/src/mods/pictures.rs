//! Pictures of the mods in the catalogue.
//!
//! They are links into the authors' repositories, without a digest and often
//! megabytes large. The launcher decodes them itself, with limits, and stores
//! small JPEG copies. So the window never sees the original file, still loads
//! nothing from the internet, and a page of twenty mods stays light.

use super::catalogue::FOLDER;
use crate::tools::Tools;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ImageReader, Limits, Rgb, RgbImage};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, Once, PoisonError};
use std::time::{Duration, Instant, SystemTime};

const MAX_BYTES: usize = 16 * 1024 * 1024;
/// The largest side of a picture that is decoded, and the memory it may take.
const MAX_SIDE: u32 = 8000;
const MAX_MEMORY: u64 = 256 * 1024 * 1024;
/// Downloads and decodings at the same time.
const AT_ONCE: usize = 4;
/// An author can replace a picture, so a stored one is not kept forever.
const FRESH: Duration = Duration::from_secs(30 * 24 * 3600);
/// A picture that could not be had is not asked for again for this long.
const PAUSE: Duration = Duration::from_secs(600);
/// What all stored pictures may take together.
const MAX_STORED: u64 = 200 * 1024 * 1024;
/// Shows through where a picture is transparent: the colour of a panel.
const BEHIND: [u8; 3] = [0x1d, 0x06, 0x30];

/// Where a picture is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    /// In a list, up to 640 pixels wide.
    Small,
    /// On the mod's own page, up to 1600 pixels wide.
    Large,
}

impl Size {
    fn bounds(self) -> (u32, u32) {
        match self {
            Self::Small => (640, 640),
            Self::Large => (1600, 1600),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Large => "large",
        }
    }
}

fn folder(data: &Path) -> PathBuf {
    data.join(FOLDER).join("pictures")
}

fn stored_at(data: &Path, address: &str, size: Size) -> PathBuf {
    let name = Sha256::digest(address.as_bytes());
    let name: String = name[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    folder(data).join(format!("{name}-{}.jpg", size.name()))
}

/// Decodes a picture and draws it, scaled down to `size`, as a JPEG.
fn shrink(bytes: &[u8], size: Size) -> Result<Vec<u8>, String> {
    let unreadable = |error: String| format!("the picture cannot be read: {error}");
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_MEMORY);
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| unreadable(error.to_string()))?;
    reader.limits(limits);
    let mut picture = reader
        .decode()
        .map_err(|error| unreadable(error.to_string()))?;
    let (width, height) = size.bounds();
    if picture.width() > width || picture.height() > height {
        picture = picture.resize(width, height, FilterType::Triangle);
    }
    let picture = picture.into_rgba8();
    let flat = RgbImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [red, green, blue, alpha] = picture.get_pixel(x, y).0;
        let over = |colour: u8, behind: u8| {
            let (colour, behind, alpha) = (u32::from(colour), u32::from(behind), u32::from(alpha));
            ((colour * alpha + behind * (255 - alpha)) / 255) as u8
        };
        Rgb([
            over(red, BEHIND[0]),
            over(green, BEHIND[1]),
            over(blue, BEHIND[2]),
        ])
    });
    let mut drawn = vec![];
    JpegEncoder::new_with_quality(&mut drawn, 82)
        .encode_image(&flat)
        .map_err(|error| format!("the picture cannot be stored: {error}"))?;
    Ok(drawn)
}

fn store(path: &Path, picture: &[u8]) -> std::io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(picture)?;
    file.persist(path)?;
    Ok(())
}

/// Deletes the oldest pictures until the rest takes at most `limit` bytes.
fn prune(folder: &Path, limit: u64) {
    let Ok(files) = fs::read_dir(folder) else {
        return;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = files
        .flatten()
        .filter_map(|file| {
            let about = file.metadata().ok().filter(fs::Metadata::is_file)?;
            Some((about.modified().ok()?, about.len(), file.path()))
        })
        .collect();
    files.sort();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    for (_, size, path) in files {
        if total <= limit {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
}

/// The stored picture, or the one `draw` makes. An old one is used when no
/// newer one can be had.
fn load(
    data: &Path,
    address: &str,
    size: Size,
    draw: impl FnOnce() -> Result<Vec<u8>, String>,
) -> Result<Vec<u8>, String> {
    let path = stored_at(data, address, size);
    let stored = fs::read(&path).ok();
    let fresh = path
        .metadata()
        .and_then(|about| about.modified())
        .is_ok_and(|at| at.elapsed().is_ok_and(|age| age < FRESH));
    if let Some(stored) = &stored
        && fresh
    {
        return Ok(stored.clone());
    }
    match draw() {
        Ok(picture) => {
            // Without room for it the picture is still shown.
            if let Err(error) = store(&path, &picture) {
                eprintln!("A picture could not be stored: {error}");
            }
            Ok(picture)
        }
        Err(error) => stored.ok_or(error),
    }
}

/// Waits until fewer than [`AT_ONCE`] pictures are being fetched and drawn.
struct Turn;

static BUSY: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

impl Turn {
    fn take() -> Self {
        let busy = BUSY.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut busy = BUSY
            .1
            .wait_while(busy, |busy| *busy >= AT_ONCE)
            .unwrap_or_else(PoisonError::into_inner);
        *busy += 1;
        Self
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *BUSY.0.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        BUSY.1.notify_one();
    }
}

/// The picture at `address`, which the catalogue names, as a JPEG.
pub fn picture(tools: &Tools, data: &Path, address: &str, size: Size) -> Result<Vec<u8>, String> {
    static FAILED: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());
    static PRUNE: Once = Once::new();
    PRUNE.call_once(|| prune(&folder(data), MAX_STORED));
    let failed = || FAILED.lock().unwrap_or_else(PoisonError::into_inner);
    load(data, address, size, || {
        let _turn = Turn::take();
        if failed().get(address).is_some_and(|at| at.elapsed() < PAUSE) {
            return Err("the picture could not be fetched a moment ago".into());
        }
        let drawn = get(tools, address).and_then(|bytes| shrink(&bytes, size));
        if drawn.is_err() {
            failed().insert(address.to_owned(), Instant::now());
        }
        drawn
    })
}

fn get(tools: &Tools, address: &str) -> Result<Vec<u8>, String> {
    let output = crate::runtime_install::curl(tools, "Showing the pictures of mods")?
        .args(["--max-time", "30", "--max-filesize"])
        .arg(MAX_BYTES.to_string())
        .arg(address)
        .output()
        .map_err(|error| format!("the HTTPS client could not start: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    if output.stdout.len() > MAX_BYTES {
        return Err("the picture is too large".into());
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

    fn drawn(width: u32, height: u32, colour: [u8; 4], format: ImageFormat) -> Vec<u8> {
        let picture = DynamicImage::from(RgbaImage::from_pixel(width, height, Rgba(colour)));
        let mut bytes = Cursor::new(vec![]);
        match format {
            ImageFormat::Jpeg => DynamicImage::from(picture.to_rgb8())
                .write_to(&mut bytes, format)
                .unwrap(),
            _ => picture.write_to(&mut bytes, format).unwrap(),
        }
        bytes.into_inner()
    }

    fn read(jpeg: &[u8]) -> RgbImage {
        assert_eq!(image::guess_format(jpeg).unwrap(), ImageFormat::Jpeg);
        image::load_from_memory(jpeg).unwrap().into_rgb8()
    }

    #[test]
    fn every_known_format_becomes_a_small_jpeg_of_the_same_shape() {
        for format in [
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::WebP,
            ImageFormat::Gif,
        ] {
            let original = drawn(1920, 1080, [200, 40, 60, 255], format);
            let small = read(&shrink(&original, Size::Small).unwrap());
            assert_eq!(small.dimensions(), (640, 360), "{format:?}");
            let large = read(&shrink(&original, Size::Large).unwrap());
            assert_eq!(large.dimensions(), (1600, 900), "{format:?}");
            let red = small.get_pixel(320, 180).0;
            assert!(
                red[0].abs_diff(200) < 12 && red[1].abs_diff(40) < 12,
                "{format:?} {red:?}"
            );
        }
        let icon = drawn(64, 64, [1, 2, 3, 255], ImageFormat::Png);
        let icon = read(&shrink(&icon, Size::Small).unwrap());
        assert_eq!(icon.dimensions(), (64, 64), "nothing is enlarged");
    }

    #[test]
    fn a_transparent_logo_stands_on_the_colour_of_a_panel() {
        let logo = drawn(32, 32, [255, 255, 255, 0], ImageFormat::Png);
        let behind = read(&shrink(&logo, Size::Small).unwrap())
            .get_pixel(16, 16)
            .0;
        assert!(
            behind
                .iter()
                .zip(BEHIND)
                .all(|(is, should)| is.abs_diff(should) < 8),
            "{behind:?}"
        );
    }

    #[test]
    fn what_is_too_large_or_no_picture_is_refused() {
        let wide = drawn(MAX_SIDE + 1, 1, [0, 0, 0, 255], ImageFormat::Png);
        assert!(shrink(&wide, Size::Small).is_err());
        // Says it is 30,000 x 30,000 pixels and is less than 100 bytes long.
        let mut bomb = drawn(1, 1, [0, 0, 0, 255], ImageFormat::Png);
        bomb[16..24].copy_from_slice(&[0, 0, 0x75, 0x30, 0, 0, 0x75, 0x30]);
        let mut sum = flate2::Crc::new();
        sum.update(&bomb[12..29]);
        bomb[29..33].copy_from_slice(&sum.sum().to_be_bytes());
        let problem = shrink(&bomb, Size::Small).unwrap_err();
        assert!(problem.contains("limit"), "{problem}");
        for text in [
            "",
            "<svg xmlns='http://www.w3.org/2000/svg'/>",
            "404: Not Found",
        ] {
            assert!(shrink(text.as_bytes(), Size::Small).is_err());
        }
    }

    #[test]
    fn a_picture_is_stored_and_survives_the_loss_of_its_source() {
        let temp = tempfile::tempdir().unwrap();
        let address = "https://raw.githubusercontent.com/a/b/main/c.png";
        let gone = || Err("no connection".to_owned());
        assert!(load(temp.path(), address, Size::Small, gone).is_err());
        let first = load(temp.path(), address, Size::Small, || Ok(b"first".to_vec()));
        assert_eq!(first.unwrap(), b"first");
        let again = load(temp.path(), address, Size::Small, || panic!("it is stored"));
        assert_eq!(again.unwrap(), b"first");
        assert!(
            load(temp.path(), address, Size::Large, gone).is_err(),
            "another size is another picture"
        );

        let old = SystemTime::now() - FRESH - Duration::from_secs(1);
        let stored = stored_at(temp.path(), address, Size::Small);
        let age = || {
            let file = fs::File::options().append(true).open(&stored).unwrap();
            file.set_modified(old).unwrap();
        };
        age();
        assert_eq!(
            load(temp.path(), address, Size::Small, gone).unwrap(),
            b"first"
        );
        let newer = load(temp.path(), address, Size::Small, || Ok(b"second".to_vec()));
        assert_eq!(newer.unwrap(), b"second");
    }

    #[test]
    fn the_oldest_pictures_make_room() {
        let temp = tempfile::tempdir().unwrap();
        for (name, age) in [("old", 300), ("older", 900), ("new", 1)] {
            let path = temp.path().join(name);
            fs::write(&path, [0; 100]).unwrap();
            let file = fs::File::options().append(true).open(&path).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(age))
                .unwrap();
        }
        prune(temp.path(), 250);
        assert!(!temp.path().join("older").exists());
        assert!(temp.path().join("old").exists() && temp.path().join("new").exists());
        prune(&temp.path().join("missing"), 0);
    }

    #[test]
    fn four_pictures_are_fetched_at_a_time() {
        static NOW: Mutex<(usize, usize)> = Mutex::new((0, 0));
        std::thread::scope(|threads| {
            for _ in 0..12 {
                threads.spawn(|| {
                    let _turn = Turn::take();
                    let mut now = NOW.lock().unwrap();
                    now.0 += 1;
                    now.1 = now.1.max(now.0);
                    drop(now);
                    std::thread::sleep(Duration::from_millis(5));
                    NOW.lock().unwrap().0 -= 1;
                });
            }
        });
        let (running, most) = *NOW.lock().unwrap();
        assert_eq!(running, 0);
        assert!((1..=AT_ONCE).contains(&most), "{most}");
    }
}
