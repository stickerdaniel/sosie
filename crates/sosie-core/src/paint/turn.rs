use tiny_skia::Transform;

const MAX_ENTRIES: usize = 1024;
const ORIENTATION: u32 = 0x0112;
const EXIF_DIRECTORY: u32 = 0x8769;
const SHORT: u32 = 3;
const LONG: u32 = 4;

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
        exif.and_then(origin).map(Turn::from).unwrap_or_default()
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

struct Tiff<'a> {
    bytes: &'a [u8],
    little_endian: bool,
}

type Entry = [u8; 12];

impl<'a> Tiff<'a> {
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

    fn origin(&self, entry: &Entry) -> Option<u32> {
        let origin = self.number(&entry[8..10]);
        (self.holds(entry, ORIENTATION, SHORT) && (1..=8).contains(&origin)).then_some(origin)
    }

    fn inner(&self, entry: &Entry) -> impl Iterator<Item = &'a Entry> {
        let points = self.holds(entry, EXIF_DIRECTORY, LONG);
        let at = points.then(|| self.number(&entry[8..]));
        at.map(|at| self.entries(at)).into_iter().flatten()
    }
}

fn origin(exif: &[u8]) -> Option<u32> {
    let little_endian = match exif.first_chunk()? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let tiff = Tiff {
        bytes: exif,
        little_endian,
    };
    tiff.entries(tiff.number(exif.get(4..8)?))
        .flat_map(|entry| std::iter::once(entry).chain(tiff.inner(entry)))
        .take(MAX_ENTRIES)
        .find_map(|entry| tiff.origin(entry))
}
