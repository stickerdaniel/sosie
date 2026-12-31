const BLOCK: u32 = 8;
const LOOKAHEAD: u32 = 8;
const REFILLED: u32 = 57;
const SMOOTHED_AHEAD: u32 = 2;
const UNREAD: usize = 4;

pub(super) struct Arrived {
    frame: Frame,
    stripes: u32,
    bytes: usize,
}

impl Arrived {
    pub fn of(jpeg: &[u8], size: (u32, u32)) -> Option<Arrived> {
        let mut rest = jpeg.get(2..)?;
        let mut tables = Tables::default();
        let (mut frame, mut stripes) = (None::<Frame>, None);
        let (mut restart, mut seen) = (0, 0u8);
        let (mut end, mut unread) = (None, 0);
        while let Some((kind, after)) = marker(rest) {
            if kind == 0xd9 {
                return None;
            }
            end = end.or(Some(jpeg.len() - after.len() - 2));
            let length = after.first_chunk().map_or(2, |b| u16::from_be_bytes(*b));
            let length = usize::from(length);
            let Some(segment) = after.get(2..length) else {
                break;
            };
            rest = &after[length..];
            match kind {
                0xc4 => define(&mut tables, segment)?,
                0xc0..=0xc2 if frame.is_none() => {
                    let read = Frame::new(kind == 0xc2, segment)?;
                    frame = Some(read).filter(|frame| (frame.width, frame.height) == size);
                    frame.as_ref()?;
                }
                0xc0..=0xcf => return None,
                0xdd => restart = u32::from(u16::from_be_bytes(*segment.first_chunk()?)),
                0xda => {
                    end = None;
                    let frame = frame.as_ref()?;
                    if stripes.is_some() {
                        stripes = Some(frame.stripes());
                        unread = UNREAD;
                        continue;
                    }
                    let scan = frame.scan(segment, &tables)?;
                    seen |= scan.iter().fold(0, |all, part| all | 1 << part.plane);
                    if !frame.progressive || seen == (1 << frame.planes.len()) - 1 {
                        let known = match marker(rest) {
                            Some(_) => frame.stripes(),
                            None => frame.stripes_in(&scan, restart, rest),
                        };
                        let ahead = if frame.progressive { SMOOTHED_AHEAD } else { 0 };
                        stripes = Some(known.saturating_sub(ahead));
                    }
                }
                _ => {}
            }
        }
        Some(Arrived {
            frame: frame?,
            stripes: stripes.unwrap_or(0),
            bytes: end.unwrap_or(jpeg.len() - unread),
        })
    }

    pub fn read<'a>(&self, jpeg: &'a [u8]) -> &'a [u8] {
        &jpeg[..self.bytes]
    }

    pub fn rows(&self, block: u32) -> u32 {
        if self.stripes == self.frame.stripes() {
            return self.frame.height;
        }
        let late = u32::from(self.frame.reads_below(block));
        (self.stripes * block).saturating_sub(late) * self.frame.down
    }
}

struct Frame {
    progressive: bool,
    width: u32,
    height: u32,
    across: u32,
    down: u32,
    planes: Vec<Plane>,
}

struct Plane {
    id: u8,
    across: u32,
    down: u32,
}

struct Part<'a> {
    plane: usize,
    first: &'a [u8],
    others: Option<&'a [u8]>,
}

impl Frame {
    fn new(progressive: bool, segment: &[u8]) -> Option<Frame> {
        let &[_, h0, h1, w0, w1, count, ref planes @ ..] = segment else {
            return None;
        };
        let planes = planes.as_chunks().0.iter().take(usize::from(count.min(4)));
        let planes = planes.map(|&[id, factors, _]| {
            let (across, down) = (u32::from(factors >> 4), u32::from(factors & 15));
            let known = (1..=4).contains(&across) && (1..=4).contains(&down);
            known.then_some(Plane { id, across, down })
        });
        let planes = planes.collect::<Option<Vec<Plane>>>()?;
        Some(Frame {
            progressive,
            width: u32::from(u16::from_be_bytes([w0, w1])),
            height: u32::from(u16::from_be_bytes([h0, h1])),
            across: planes.iter().map(|p| p.across).max()?,
            down: planes.iter().map(|p| p.down).max()?,
            planes,
        })
    }

    fn stripes(&self) -> u32 {
        self.height.div_ceil(BLOCK * self.down)
    }

    fn scan<'a>(&self, segment: &[u8], tables: &Tables<'a>) -> Option<Vec<Part<'a>>> {
        let (&count @ 1..=4, parts) = segment.split_first()? else {
            return None;
        };
        let (parts, spectrum) = parts.split_at_checked(usize::from(count) * 2)?;
        if self.progressive && spectrum.first() != Some(&0) {
            return Some(Vec::new());
        }
        let parts = parts.as_chunks().0.iter().map(|&[id, places]| {
            Some(Part {
                plane: self.planes.iter().position(|p| p.id == id)?,
                first: tables[0][usize::from(places >> 4 & 3)],
                others: (!self.progressive).then_some(tables[1][usize::from(places & 3)]),
            })
        });
        parts.collect()
    }

    fn stripes_in(&self, scan: &[Part], restart: u32, data: &[u8]) -> u32 {
        let (mut across, mut down, mut rows_in_stripe) = (self.across, self.down, 1);
        let mut blocks: Vec<u32> = Vec::new();
        for part in scan {
            let plane = &self.planes[part.plane];
            blocks.push(plane.across * plane.down);
        }
        let codes: Vec<_> = scan
            .iter()
            .map(|part| (Codes::of(part.first), part.others.map(Codes::of)))
            .collect();
        let (mut width, mut height) = (self.width, self.height);
        if let [part] = scan {
            let plane = &self.planes[part.plane];
            width = (width * plane.across).div_ceil(across);
            height = (height * plane.down).div_ceil(down);
            (across, down, rows_in_stripe) = (1, 1, plane.down);
            blocks = vec![1];
        }
        let (columns, rows) = (
            width.div_ceil(BLOCK * across),
            height.div_ceil(BLOCK * down),
        );
        let mut bits = Bits::new(data);
        let mut left = restart;
        let mut unit = || {
            if restart > 0 {
                if left == 0 {
                    bits.restart()?;
                    left = restart;
                }
                left -= 1;
            }
            for (codes, &blocks) in codes.iter().zip(&blocks) {
                for _ in 0..blocks {
                    bits.skip_block(codes)?;
                }
            }
            Some(())
        };
        let whole = (0..rows).take_while(|_| (0..columns).all(|_| unit().is_some()));
        match whole.count() as u32 {
            all if all == rows => self.stripes(),
            some => some / rows_in_stripe,
        }
    }

    fn reads_below(&self, block: u32) -> bool {
        let stretched = |plane: &Plane| {
            let fits = |size: &u32| {
                (self.across * block).is_multiple_of(plane.across * size)
                    && (self.down * block).is_multiple_of(plane.down * size)
            };
            let sizes = (0..).map(|times| block << times);
            let size = sizes.take_while(|&s| s <= BLOCK).filter(fits).last();
            let size = size.unwrap_or(block);
            let across = self.across * block / (plane.across * size);
            let down = self.down * block / (plane.down * size);
            across <= 2 && down == 2
        };
        block > 1 && self.planes.iter().any(stretched)
    }
}

fn marker(data: &[u8]) -> Option<(u8, &[u8])> {
    let at = data
        .windows(2)
        .position(|m| m[0] == 0xff && !matches!(m[1], 0 | 0xd0..=0xd7 | 0xff))?;
    Some((data[at + 1], &data[at + 2..]))
}

#[derive(Clone, Copy, Default)]
struct Length {
    end: u32,
    skipped: u32,
}

#[derive(Default)]
struct Codes<'a> {
    lengths: [Length; 16],
    symbols: &'a [u8],
    short: Vec<(u8, u8)>,
}

impl<'a> Codes<'a> {
    fn of(table: &'a [u8]) -> Codes<'a> {
        let Some((counts, symbols)) = table.split_first_chunk::<16>() else {
            return Codes::default();
        };
        let (mut code, mut known) = (0u32, 0u32);
        let lengths = counts.map(|count| {
            code <<= 1;
            let skipped = known.wrapping_sub(code);
            code += u32::from(count);
            known += u32::from(count);
            Length { end: code, skipped }
        });
        let mut codes = Codes {
            lengths,
            symbols,
            short: Vec::new(),
        };
        let first = |ahead: u32| {
            let found = |bits| Some((bits as u8, codes.symbol(ahead >> (LOOKAHEAD - bits), bits)?));
            (1..=LOOKAHEAD).find_map(found).unwrap_or_default()
        };
        codes.short = (0..1 << LOOKAHEAD).map(first).collect();
        codes
    }

    fn symbol(&self, code: u32, bits: u32) -> Option<u8> {
        let length = self.lengths.get(bits as usize - 1)?;
        let at = code.wrapping_add(length.skipped) as usize;
        let known = code < length.end;
        known.then(|| self.symbols.get(at).copied().unwrap_or(0))
    }
}

type Tables<'a> = [[&'a [u8]; 4]; 2];

fn define<'a>(tables: &mut Tables<'a>, mut segment: &'a [u8]) -> Option<()> {
    while let Some((&place, rest)) = segment.split_first() {
        let known = rest.first_chunk::<16>()?.iter().copied().map(usize::from);
        let (table, rest) = rest.split_at_checked(16 + known.sum::<usize>())?;
        *tables
            .get_mut(usize::from(place >> 4))?
            .get_mut(usize::from(place & 15))? = table;
        segment = rest;
    }
    Some(())
}

struct Bits<'a> {
    data: &'a [u8],
    held: u64,
    count: u32,
    at_marker: bool,
    dry: bool,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Bits<'a> {
        Bits {
            data,
            held: 0,
            count: 0,
            at_marker: false,
            dry: false,
        }
    }

    fn need(&mut self, count: u32) -> Option<()> {
        if self.count >= count {
            return Some(());
        }
        while self.count < REFILLED && !self.at_marker {
            let (&byte, rest) = self.data.split_first()?;
            self.data = rest;
            if byte == 0xff {
                let after = self.data.iter().position(|&b| b != 0xff)?;
                self.at_marker = self.data[after] != 0;
                self.data = &self.data[after + 1..];
                if self.at_marker {
                    break;
                }
            }
            self.held = self.held << 8 | u64::from(byte);
            self.count += 8;
        }
        if self.count < count {
            self.dry = true;
            self.held <<= REFILLED - self.count;
            self.count = REFILLED;
        }
        Some(())
    }

    fn take(&mut self, count: u32) -> Option<u32> {
        self.need(count)?;
        self.count -= count;
        Some((self.held >> self.count) as u32 & ((1 << count) - 1))
    }

    fn symbol(&mut self, codes: &Codes) -> Option<u8> {
        self.need(LOOKAHEAD)?;
        let ahead = (self.held >> (self.count - LOOKAHEAD)) as u8;
        let &(bits, symbol) = codes.short.get(usize::from(ahead))?;
        if bits > 0 {
            self.count -= u32::from(bits);
            return Some(symbol);
        }
        let mut code = self.take(LOOKAHEAD + 1)?;
        for bits in LOOKAHEAD + 1..=16 {
            if let Some(symbol) = codes.symbol(code, bits) {
                return Some(symbol);
            }
            code = code << 1 | self.take(1)?;
        }
        Some(0)
    }

    fn skip_block(&mut self, (first, others): &(Codes, Option<Codes>)) -> Option<()> {
        if self.dry {
            return Some(());
        }
        let size = self.symbol(first)?;
        self.take(u32::from(size.min(16)))?;
        let Some(others) = others else {
            return Some(());
        };
        let mut at = 1;
        while at < 64 {
            let symbol = self.symbol(others)?;
            let (zeros, size) = (symbol >> 4, symbol & 15);
            if size == 0 && zeros < 15 {
                break;
            }
            self.take(u32::from(size))?;
            at += u32::from(zeros) + 1;
        }
        Some(())
    }

    fn restart(&mut self) -> Option<()> {
        if !self.at_marker {
            let ends = |m: &[u8]| m[0] == 0xff && !matches!(m[1], 0 | 0xff);
            let at = self.data.windows(2).position(ends)?;
            self.data = &self.data[at + 2..];
        }
        *self = Bits::new(self.data);
        Some(())
    }
}
