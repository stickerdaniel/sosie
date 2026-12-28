use tiny_skia::Transform;

const MAX_ENTRIES: usize = 1024;
const ORIENTATION: u32 = 0x0112;
const RESOLUTION: (u32, u32) = (0x011a, 0x011b);
const RESOLUTION_UNIT: u32 = 0x0128;
const INCH: u32 = 2;
const EXIF_DIRECTORY: u32 = 0x8769;
const PIXELS: (u32, u32) = (0xa002, 0xa003);
const SHORT: u32 = 3;
const LONG: u32 = 4;
const RATIONAL: u32 = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Turn {
    pub swaps: bool,
    pub from_right: bool,
    pub from_bottom: bool,
}

impl Turn {
    pub fn of(image: &[u8]) -> Turn {
        let exif = if image.starts_with(b"\x89PNG\r\n\x1a\n") {
            png_exif(&image[8..])
        } else if image.starts_with(&[0xff, 0xd8]) {
            jpeg_exif(&image[2..])
        } else {
            None
        };
        let tiff = exif.and_then(Tiff::new);
        let origin = tiff.and_then(|tiff| {
            tiff.first(|entry| {
                tiff.short(entry, ORIENTATION)
                    .filter(|v| (1..=8).contains(v))
            })
        });
        origin.map(Turn::from).unwrap_or_default()
    }

    pub fn size<T>(self, (width, height): (T, T)) -> (T, T) {
        if self.swaps {
            (height, width)
        } else {
            (width, height)
        }
    }

    pub fn stored(self, [x, y, w, h]: [f32; 4], (width, height): (f32, f32)) -> [f32; 4] {
        let x = if self.from_right { width - x - w } else { x };
        let y = if self.from_bottom { height - y - h } else { y };
        if self.swaps {
            [y, x, h, w]
        } else {
            [x, y, w, h]
        }
    }

    pub fn upright(self, (width, height): (f32, f32)) -> Transform {
        let (x, left) = if self.from_right {
            (-1.0, width)
        } else {
            (1.0, 0.0)
        };
        let (y, top) = if self.from_bottom {
            (-1.0, height)
        } else {
            (1.0, 0.0)
        };
        if self.swaps {
            Transform::from_row(0.0, y, x, 0.0, left, top)
        } else {
            Transform::from_row(x, 0.0, 0.0, y, left, top)
        }
    }
}

impl From<u32> for Turn {
    fn from(origin: u32) -> Turn {
        Turn {
            swaps: origin >= 5,
            from_right: matches!(origin, 2 | 3 | 6 | 7),
            from_bottom: matches!(origin, 3 | 4 | 7 | 8),
        }
    }
}

pub(super) fn natural_size(image: &[u8], pixels: (u32, u32)) -> (u32, u32) {
    let exif = image.strip_prefix(&[0xff, 0xd8]).and_then(jpeg_exif);
    let own = exif.and_then(Tiff::new).and_then(|tiff| {
        let unit = tiff.first(|entry| tiff.short(entry, RESOLUTION_UNIT));
        let side = |pixels: u32, resolution: u32, tag: u32| {
            let resolution = tiff.first(|entry| tiff.ratio(entry, resolution))?;
            let whole = |entry: &Entry| tiff.short(entry, tag).or_else(|| tiff.long(entry, tag));
            let side = tiff.first(whole)?;
            let shown = (pixels * 72) as f32 / resolution;
            (side > 0 && shown.round() == side as f32).then_some(side)
        };
        let width = side(pixels.0, RESOLUTION.0, PIXELS.0)?;
        let height = side(pixels.1, RESOLUTION.1, PIXELS.1)?;
        (unit == Some(INCH)).then_some((width, height))
    });
    own.unwrap_or(pixels)
}

fn png_exif(mut chunks: &[u8]) -> Option<&[u8]> {
    loop {
        let (length, rest) = chunks.split_first_chunk::<4>()?;
        let (kind, rest) = rest.split_first_chunk::<4>()?;
        let length = u32::from_be_bytes(*length) as usize;
        match kind {
            b"eXIf" => return rest.get(..length),
            b"IDAT" | b"IEND" => return None,
            _ => chunks = rest.get(length.checked_add(4)?..)?,
        }
    }
}

fn jpeg_exif(mut segments: &[u8]) -> Option<&[u8]> {
    loop {
        let marker = segments
            .windows(2)
            .position(|m| m[0] == 0xff && !matches!(m[1], 0 | 0xff))?;
        let (kind, rest) = segments[marker + 1..].split_first()?;
        let length = usize::from(u16::from_be_bytes(*rest.first_chunk()?));
        let segment = rest.get(2..length)?;
        match kind {
            0xda => return None,
            0xe1 if segment.len() > 6 && segment.starts_with(b"Exif\0") => {
                return Some(&segment[6..]);
            }
            _ => segments = &rest[length..],
        }
    }
}

#[derive(Clone, Copy)]
struct Tiff<'a> {
    bytes: &'a [u8],
    little_endian: bool,
}

type Entry = [u8; 12];

impl<'a> Tiff<'a> {
    fn new(bytes: &'a [u8]) -> Option<Tiff<'a>> {
        let little_endian = match bytes.first_chunk()? {
            b"II" => true,
            b"MM" => false,
            _ => return None,
        };
        Some(Tiff {
            bytes,
            little_endian,
        })
    }

    fn first<T>(&self, read: impl Fn(&Entry) -> Option<T>) -> Option<T> {
        let root = self.entries(self.number(self.bytes.get(4..8)?));
        root.flat_map(|entry| std::iter::once(entry).chain(self.inner(entry)))
            .take(MAX_ENTRIES)
            .find_map(read)
    }

    fn number(&self, digits: &[u8]) -> u32 {
        let add = |number: u32, &digit: &u8| number << 8 | u32::from(digit);
        if self.little_endian {
            digits.iter().rev().fold(0, add)
        } else {
            digits.iter().fold(0, add)
        }
    }

    fn entries(&self, at: u32) -> impl Iterator<Item = &'a Entry> {
        let list = self.bytes.get(at as usize..).unwrap_or_default();
        let (count, entries) = list.split_at_checked(2).unwrap_or_default();
        let count = self.number(count) as usize;
        entries.as_chunks().0.iter().take(count)
    }

    fn holds(&self, entry: &Entry, tag: u32, kind: u32) -> bool {
        let [found, of] = [&entry[..2], &entry[2..4]].map(|digits| self.number(digits));
        (found, of, self.number(&entry[4..8])) == (tag, kind, 1)
    }

    fn short(&self, entry: &Entry, tag: u32) -> Option<u32> {
        let held = self.holds(entry, tag, SHORT);
        held.then(|| self.number(&entry[8..10]))
    }

    fn long(&self, entry: &Entry, tag: u32) -> Option<u32> {
        let held = self.holds(entry, tag, LONG);
        held.then(|| self.number(&entry[8..]))
    }

    fn ratio(&self, entry: &Entry, tag: u32) -> Option<f32> {
        let held = self.holds(entry, tag, RATIONAL);
        let at = held.then(|| self.number(&entry[8..]) as usize)?;
        let (above, below) = self.bytes.get(at..)?.get(..8)?.split_at(4);
        match self.number(below) {
            0 => Some(0.0),
            below => Some(self.number(above) as f32 / below as f32),
        }
    }

    fn inner(&self, entry: &Entry) -> impl Iterator<Item = &'a Entry> {
        let at = self.long(entry, EXIF_DIRECTORY);
        at.map(|at| self.entries(at)).into_iter().flatten()
    }
}
