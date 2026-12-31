use super::arrived::{Bits, Codes, Frame, Tables, BLOCK, END_OF_IMAGE};
use std::iter::repeat_n;

pub(super) const MOST_SCANS: usize = 100;
const INVALID_CODE: usize = 17;
const LOOKED_AHEAD: usize = 64;
const UNKNOWN_MARKER: &[u8] = &[0xff, 0x02, 0, 2, 0xff, 0xd9];

pub(super) struct Scan<'a> {
    pub segment: &'a [u8],
    pub tables: Tables<'a>,
    pub restart: u32,
    pub data: &'a [u8],
}

struct Stop<'a> {
    at: Bits<'a>,
    then: Vec<bool>,
    marker: &'static [u8],
}

type Walked<'a> = Result<(), Option<Stop<'a>>>;

pub(super) fn ending(frame: &Frame, scans: &[Scan], jpeg: &[u8]) -> Option<(usize, Vec<u8>)> {
    let (last, before) = scans.split_last()?;
    let (parts, band) = last.header(frame)?;
    let walked = if !frame.progressive {
        last.read_whole_blocks(frame, &parts)?
    } else if band.first > 0 {
        let (columns, rows) = frame.blocks(parts[0].plane);
        let mut known = vec![0; columns as usize * rows as usize];
        for scan in before.iter().filter(|_| band.refines) {
            let (own, band) = scan.header(frame)?;
            if band.first > 0 && own[0].plane == parts[0].plane {
                scan.read_band(band, &own[0], columns, &mut known).ok()?;
            }
        }
        last.read_band(band, &parts[0], columns, &mut known)
    } else if band.refines {
        last.refine_lights(frame, &parts)
    } else {
        Err(None)
    };
    Some(match walked {
        Ok(()) => {
            let filled = jpeg.iter().rev().take_while(|&&byte| byte == 0xff);
            (jpeg.len() - filled.count(), END_OF_IMAGE.to_vec())
        }
        Err(None) => (jpeg.len(), Vec::new()),
        Err(Some(stop)) => stop.written(jpeg),
    })
}

struct Part<'a> {
    plane: usize,
    light: &'a [u8],
    others: &'a [u8],
}

#[derive(Clone, Copy)]
struct Band {
    first: u32,
    last: u32,
    refines: bool,
    has_runs: bool,
}

impl Band {
    fn places(&self, from: u32) -> u64 {
        if from > self.last {
            return 0;
        }
        u64::MAX << from & u64::MAX >> (63 - self.last)
    }
}

impl<'a> Scan<'a> {
    fn header(&self, frame: &Frame) -> Option<(Vec<Part<'a>>, Band)> {
        let (&count @ 1..=4, parts) = self.segment.split_first()? else {
            return None;
        };
        let (parts, spectrum) = parts.split_at_checked(usize::from(count) * 2)?;
        let &[first, last @ 0..=63, precision, ..] = spectrum else {
            return None;
        };
        let parts = parts.as_chunks().0.iter().map(|&[id, places]| {
            Some(Part {
                plane: frame.plane(id)?,
                light: self.tables[0][usize::from(places >> 4 & 3)],
                others: self.tables[1][usize::from(places & 3)],
            })
        });
        let band = Band {
            first: first.into(),
            last: last.into(),
            refines: precision >> 4 != 0,
            has_runs: frame.progressive,
        };
        let known = !frame.progressive || first == 0 || first <= last && count == 1;
        let parts = parts.collect::<Option<_>>()?;
        known.then_some((parts, band))
    }

    fn units(&self, frame: &Frame, parts: &[Part]) -> (u32, Vec<u32>) {
        let ((across, down), blocks) = match parts {
            [part] => (frame.blocks(part.plane), vec![1]),
            _ => {
                let coded = parts.iter().map(|part| frame.coded(part.plane));
                (frame.units(), coded.collect())
            }
        };
        (across * down, blocks)
    }

    fn restarted(&self, left: &mut u32, bits: &mut Bits<'a>) -> Result<bool, Option<Stop<'a>>> {
        if self.restart == 0 {
            return Ok(false);
        }
        let due = *left == 0;
        if due {
            bits.restart().ok_or(None)?;
            *left = self.restart;
        }
        *left -= 1;
        Ok(due)
    }

    fn refine_lights(&self, frame: &Frame, parts: &[Part]) -> Walked<'a> {
        let (units, blocks) = self.units(frame, parts);
        let mut bits = Bits::new(self.data);
        let mut left = self.restart;
        for _ in 0..units {
            self.restarted(&mut left, &mut bits)?;
            for _ in 0..blocks.iter().sum() {
                let at = bits;
                bits.take(1).ok_or(Stop::new(at, Vec::new()))?;
            }
        }
        Ok(())
    }

    fn read_band(&self, band: Band, part: &Part, columns: u32, known: &mut [u64]) -> Walked<'a> {
        let codes = Codes::of(part.others);
        let mut bits = Bits::new(self.data);
        let (mut left, mut run) = (self.restart, 0);
        for (at, known) in known.iter_mut().enumerate() {
            if self.restarted(&mut left, &mut bits)? {
                run = 0;
            }
            if bits.is_dry() {
                continue;
            }
            if band.refines {
                let mut block = Refined {
                    places: *known & band.places(band.first),
                    found: 0,
                    corrections: Vec::new(),
                    bits,
                    run,
                };
                if block.read(band, &codes).is_none() {
                    let ends_row = (at + 1).is_multiple_of(columns as usize);
                    return Err(block.stop(bits, run, part.others, ends_row));
                }
                *known |= block.found;
                (bits, run) = (block.bits, block.run);
            } else if run > 0 {
                run -= 1;
            } else {
                let read = first_values(band, &codes, &mut bits, known);
                run = read.map_err(|at| Stop::new(at, vec![true; LOOKED_AHEAD]))?;
            }
        }
        Ok(())
    }

    fn read_whole_blocks(&self, frame: &Frame, parts: &[Part]) -> Option<Walked<'a>> {
        let band = Band {
            first: 1,
            last: 63,
            refines: false,
            has_runs: false,
        };
        let codes = parts.iter().map(|part| {
            let mut sizes = 1..=10;
            let next = sizes.find_map(|size| Some((code_of(part.others, size)?, size)))?;
            let next = next.0.into_iter().chain(repeat_n(true, next.1.into()));
            let light = Codes::of(part.light);
            Some((light, Codes::of(part.others), next.collect::<Vec<_>>()))
        });
        let codes = codes.collect::<Option<Vec<_>>>()?;
        let (units, blocks) = self.units(frame, parts);
        let mut bits = Bits::new(self.data);
        let mut left = self.restart;
        let mut unit = || {
            self.restarted(&mut left, &mut bits)?;
            if bits.is_dry() {
                return Ok(());
            }
            for ((light, others, next), &blocks) in codes.iter().zip(&blocks) {
                let stop = |at, codes| {
                    let open = next.iter().copied().cycle().take(LOOKED_AHEAD * 3 / 2);
                    let then = repeat_n(true, codes * INVALID_CODE).chain(open);
                    let stop = Stop::new(at, then.collect());
                    stop.map(|stop| Stop {
                        marker: UNKNOWN_MARKER,
                        ..stop
                    })
                };
                for _ in 0..blocks {
                    let at = bits;
                    let size = bits.symbol(light).ok_or_else(|| stop(at, 1))?;
                    let size = u32::from(size.min(16));
                    bits.take(size).ok_or_else(|| stop(at, 1))?;
                    first_values(band, others, &mut bits, &mut 0).map_err(|at| stop(at, 2))?;
                }
            }
            Ok(())
        };
        Some((0..units).try_for_each(|_| unit()))
    }
}

fn first_values<'a>(
    band: Band,
    codes: &Codes,
    bits: &mut Bits<'a>,
    known: &mut u64,
) -> Result<u32, Bits<'a>> {
    let mut place = band.first;
    while place <= band.last {
        let before = *bits;
        let symbol = bits.symbol(codes).ok_or(before)?;
        let (zeros, size) = (u32::from(symbol >> 4), u32::from(symbol & 15));
        place += zeros;
        if size > 0 {
            bits.take(size).ok_or(before)?;
            *known |= 1 << place.min(63);
        } else if zeros < 15 {
            if !band.has_runs {
                return Ok(0);
            }
            let more = bits.take(zeros).ok_or(before)?;
            return Ok((1 << zeros) + more - 1);
        }
        place += 1;
    }
    Ok(0)
}

struct Refined<'a> {
    places: u64,
    found: u64,
    corrections: Vec<bool>,
    bits: Bits<'a>,
    run: u32,
}

impl<'a> Refined<'a> {
    fn correct(&mut self) -> Option<()> {
        let bit = self.bits.take(1)? == 1;
        self.corrections.push(bit);
        Some(())
    }

    fn read(&mut self, band: Band, codes: &Codes) -> Option<()> {
        let mut place = band.first;
        while self.run == 0 && place <= band.last {
            let symbol = self.bits.symbol(codes)?;
            let (mut zeros, size) = (u32::from(symbol >> 4), symbol & 15);
            if size > 0 {
                self.bits.take(1)?;
            } else if zeros < 15 {
                self.run = (1 << zeros) + self.bits.take(zeros)?;
                break;
            }
            while place <= band.last {
                if self.places >> place & 1 == 1 {
                    self.correct()?;
                } else if zeros == 0 {
                    break;
                } else {
                    zeros -= 1;
                }
                place += 1;
            }
            if size > 0 {
                self.found |= 1 << place.min(63);
            }
            place += 1;
        }
        if self.run > 0 {
            for _ in 0..(self.places & band.places(place)).count_ones() {
                self.correct()?;
            }
            self.run -= 1;
        }
        Some(())
    }

    fn stop(self, start: Bits<'a>, run: u32, table: &[u8], ends_row: bool) -> Option<Stop<'a>> {
        if run > 0 {
            return Stop::new(self.bits, Vec::new());
        }
        let mut then = Vec::new();
        if let Some(end) = code_of(table, 0).filter(|_| !ends_row) {
            let missing = self.places.count_ones() as usize - self.corrections.len();
            then.extend(end);
            then.extend(self.corrections);
            then.extend(repeat_n(false, missing));
        }
        then.extend([true; LOOKED_AHEAD]);
        Stop::new(start, then)
    }
}

fn code_of(table: &[u8], symbol: u8) -> Option<Vec<bool>> {
    let (counts, symbols) = table.split_first_chunk::<16>()?;
    let place = symbols.iter().position(|&s| s == symbol)? as u32;
    let (mut code, mut known) = (0, 0);
    for (at, &count) in counts.iter().enumerate() {
        let count = u32::from(count);
        code <<= 1;
        if place < known + count {
            code += place - known;
            return Some((0..=at).rev().map(|bit| code >> bit & 1 == 1).collect());
        }
        code += count;
        known += count;
    }
    None
}

impl<'a> Stop<'a> {
    fn new(at: Bits<'a>, then: Vec<bool>) -> Option<Stop<'a>> {
        Some(Stop {
            at,
            then,
            marker: &[],
        })
    }

    fn written(self, jpeg: &[u8]) -> (usize, Vec<u8>) {
        let mut end = jpeg.len() - self.at.unread();
        let held = self.at.held();
        for _ in 0..held.div_ceil(BLOCK) {
            let stuffed = jpeg[..end].ends_with(&[0xff, 0]);
            end -= 1;
            while stuffed && jpeg[end - 1] == 0xff {
                end -= 1;
            }
        }
        let read = (BLOCK - held % BLOCK) % BLOCK;
        let fill = self.then.last() == Some(&true);
        let read = (0..read).map(|bit| jpeg[end] << bit & 128 != 0);
        let mut bits: Vec<bool> = read.chain(self.then).collect();
        bits.resize(bits.len().next_multiple_of(8), fill);
        let mut tail = Vec::new();
        for bits in bits.chunks(8) {
            let byte = bits.iter().fold(0, |byte, &bit| byte << 1 | u8::from(bit));
            tail.push(byte);
            tail.extend((byte == 0xff).then_some(0));
        }
        tail.extend(self.marker);
        (end, tail)
    }
}
