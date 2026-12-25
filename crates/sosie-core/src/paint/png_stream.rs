use std::num::NonZeroUsize;

const BPP: usize = 4;
const CHUNK: usize = 256 * 1024;
const WINDOW: usize = 32 * 1024;
const LEVEL: i32 = 6;
const SINGLE_CHUNK_LEVEL: i32 = 9;
const LARGE: usize = 64 << 20;
const LARGE_WORKERS: usize = 16;

fn cost(buf: &[u8]) -> u64 {
    buf.chunks(64)
        .map(|c| {
            c.iter()
                .map(|&b| u32::from((b as i8).unsigned_abs()))
                .sum::<u32>()
        })
        .map(u64::from)
        .sum()
}

fn up(prev: &[u8], cur: &[u8], out: &mut [u8]) {
    for ((o, &x), &b) in out.iter_mut().zip(cur).zip(prev) {
        *o = x.wrapping_sub(b);
    }
}

fn sub(_: &[u8], cur: &[u8], out: &mut [u8]) {
    out[..BPP].copy_from_slice(&cur[..BPP]);
    for ((o, &x), &a) in out[BPP..].iter_mut().zip(&cur[BPP..]).zip(cur) {
        *o = x.wrapping_sub(a);
    }
}

fn avg(prev: &[u8], cur: &[u8], out: &mut [u8]) {
    for ((o, &x), &b) in out[..BPP].iter_mut().zip(cur).zip(prev) {
        *o = x.wrapping_sub(b >> 1);
    }
    for (((o, &x), &a), &b) in out[BPP..]
        .iter_mut()
        .zip(&cur[BPP..])
        .zip(cur)
        .zip(&prev[BPP..])
    {
        *o = x.wrapping_sub((a & b) + ((a ^ b) >> 1));
    }
}

fn paeth(prev: &[u8], cur: &[u8], out: &mut [u8]) {
    up(&prev[..BPP], &cur[..BPP], &mut out[..BPP]);
    for ((((o, &x), &a), &b), &c) in out[BPP..]
        .iter_mut()
        .zip(&cur[BPP..])
        .zip(cur)
        .zip(&prev[BPP..])
        .zip(prev)
    {
        let (ai, bi, ci) = (i16::from(a), i16::from(b), i16::from(c));
        let pa = (bi - ci).abs();
        let pb = (ai - ci).abs();
        let pc = (ai + bi - 2 * ci).abs();
        let predicted = if pa <= pb && pa <= pc {
            a
        } else if pb <= pc {
            b
        } else {
            c
        };
        *o = x.wrapping_sub(predicted);
    }
}

type RowFilter = fn(&[u8], &[u8], &mut [u8]);

const FILTERS: [(u8, RowFilter); 4] = [(2, up), (1, sub), (3, avg), (4, paeth)];

fn filter_row(prev: &[u8], cur: &[u8], out: &mut [u8], scratch: &mut [u8]) {
    let (kind, row) = out.split_at_mut(1);
    let mut min = u64::MAX;
    for (code, filter) in FILTERS {
        filter(prev, cur, scratch);
        let c = cost(scratch);
        if c <= min {
            min = c;
            kind[0] = code;
            row.copy_from_slice(scratch);
            if c == 0 {
                break;
            }
        }
    }
}

fn filter_rows(rgba: &[u8], stride: usize, first: usize, out: &mut [u8]) {
    let zeros = vec![0; stride];
    let mut scratch = vec![0; stride];
    for (k, dst) in out.chunks_exact_mut(stride + 1).enumerate() {
        let y = first + k;
        let prev = match y {
            0 => &zeros[..],
            _ => &rgba[(y - 1) * stride..y * stride],
        };
        filter_row(prev, &rgba[y * stride..(y + 1) * stride], dst, &mut scratch);
    }
}

fn deflate(
    d: &mut zlib_rs::Deflate,
    input: &[u8],
    out: &mut [u8],
    flush: zlib_rs::DeflateFlush,
) -> Option<usize> {
    let before = (d.total_in(), d.total_out());
    let status = d.compress(input, out, flush).ok()?;
    let used = (d.total_in() - before.0) as usize;
    let written = (d.total_out() - before.1) as usize;
    let done = match flush {
        zlib_rs::DeflateFlush::Finish => matches!(status, zlib_rs::Status::StreamEnd),
        _ => matches!(status, zlib_rs::Status::Ok) && written < out.len(),
    };
    (done && used == input.len()).then_some(written)
}

fn single(filtered: &[u8]) -> Option<Vec<u8>> {
    let mut d = zlib_rs::Deflate::new(SINGLE_CHUNK_LEVEL, true, 15);
    let mut out = vec![0; zlib_rs::compress_bound(filtered.len())];
    let len = deflate(&mut d, filtered, &mut out, zlib_rs::DeflateFlush::Finish)?;
    out.truncate(len);
    Some(out)
}

struct Piece {
    deflated: Vec<u8>,
    adler: u32,
    len: usize,
}

fn pieces(
    rgba: &[u8],
    stride: usize,
    total: usize,
    chunks: std::ops::Range<usize>,
) -> Option<Vec<Piece>> {
    let row = stride + 1;
    let last = total.div_ceil(CHUNK);
    let mut next_row = (chunks.start * CHUNK).saturating_sub(WINDOW) / row;
    let mut base = next_row * row;
    let mut filtered = Vec::new();
    let mut d = zlib_rs::Deflate::new(LEVEL, false, 15);
    let mut out = vec![0; zlib_rs::compress_bound(CHUNK)];
    chunks
        .map(|i| {
            let end_row = ((i + 1) * CHUNK).min(total).div_ceil(row);
            let known = filtered.len();
            filtered.resize(known + (end_row - next_row) * row, 0);
            filter_rows(rgba, stride, next_row, &mut filtered[known..]);
            next_row = end_row;
            let from = (i * CHUNK).saturating_sub(WINDOW);
            filtered.drain(..from - base);
            base = from;
            let start = i * CHUNK - base;
            let end = ((i + 1) * CHUNK).min(total) - base;
            d.reset();
            if i > 0 {
                d.set_dictionary(&filtered[start - WINDOW..start]).ok()?;
            }
            let flush = if i + 1 == last {
                zlib_rs::DeflateFlush::Finish
            } else {
                zlib_rs::DeflateFlush::SyncFlush
            };
            let input = &filtered[start..end];
            let len = deflate(&mut d, input, &mut out, flush)?;
            Some(Piece {
                deflated: out[..len].to_vec(),
                adler: zlib_rs::adler32::adler32(1, input),
                len: input.len(),
            })
        })
        .collect()
}

pub(super) fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, NonZeroUsize::get)
}

pub(super) fn zlib(rgba: &[u8], width: u32, height: u32, threads: usize) -> Option<Vec<u8>> {
    let stride = width as usize * BPP;
    let total = height as usize * (stride + 1);
    if total <= CHUNK {
        let mut filtered = vec![0; total];
        filter_rows(rgba, stride, 0, &mut filtered);
        return single(&filtered);
    }
    let count = total.div_ceil(CHUNK);
    let most = if total > LARGE { LARGE_WORKERS } else { count };
    let workers = threads.clamp(1, count).min(most).min(height as usize);
    let per = count.div_ceil(workers);
    let parts: Vec<Piece> = if workers == 1 {
        pieces(rgba, stride, total, 0..count)?
    } else {
        let ranges: Vec<_> = (0..count)
            .step_by(per)
            .map(|first| first..(first + per).min(count))
            .collect();
        std::thread::scope(|s| {
            let handles: Vec<_> = ranges
                .iter()
                .map(|r| {
                    let r = r.clone();
                    std::thread::Builder::new()
                        .spawn_scoped(s, move || pieces(rgba, stride, total, r))
                        .ok()
                })
                .collect();
            handles
                .into_iter()
                .zip(&ranges)
                .map(|(h, r)| match h {
                    Some(h) => h.join().ok().flatten(),
                    None => pieces(rgba, stride, total, r.clone()),
                })
                .collect::<Option<Vec<_>>>()
        })?
        .into_iter()
        .flatten()
        .collect()
    };
    let mut out = Vec::with_capacity(parts.iter().map(|p| p.deflated.len()).sum::<usize>() + 6);
    out.extend([0x78, 0x9c]);
    let mut adler = 1;
    for p in &parts {
        out.extend_from_slice(&p.deflated);
        adler = zlib_rs::adler32::adler32_combine(adler, p.adler, p.len as u64);
    }
    out.extend(adler.to_be_bytes());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32) -> Vec<u8> {
        let mut x: u32 = 0x9e37_79b9;
        (0..width * height)
            .flat_map(|i| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                if (i / width) % 7 < 3 {
                    [(i % 256) as u8, 40, 90, 255]
                } else {
                    [x as u8, (x >> 8) as u8, (x >> 16) as u8, (x >> 24) as u8]
                }
            })
            .collect()
    }

    fn inflate(zlib: &[u8]) -> Vec<u8> {
        let mut out = vec![0; 64 << 20];
        let (data, code) =
            zlib_rs::decompress_slice(&mut out, zlib, zlib_rs::InflateConfig::default());
        assert_eq!(code, zlib_rs::ReturnCode::Ok);
        data.to_vec()
    }

    #[test]
    fn every_thread_count_gives_the_same_stream() {
        for (w, h) in [(700, 500), (70_000, 1), (40_000, 3)] {
            let rgba = image(w, h);
            let one = zlib(&rgba, w, h, 1).unwrap();
            assert_eq!(inflate(&one).len(), h as usize * (w as usize * BPP + 1));
            for t in [2, 3, 4, 8, 64] {
                assert!(zlib(&rgba, w, h, t).unwrap() == one, "{w}x{h}, {t} threads");
            }
        }
    }

    #[test]
    fn the_stream_inflates_to_the_filtered_rows() {
        for (w, h) in [(700, 500), (40, 30)] {
            let rgba = image(w, h);
            let stride = w as usize * BPP;
            let mut filtered = vec![0; h as usize * (stride + 1)];
            filter_rows(&rgba, stride, 0, &mut filtered);
            assert!(
                inflate(&zlib(&rgba, w, h, 4).unwrap()) == filtered,
                "{w}x{h}"
            );
        }
    }
}
