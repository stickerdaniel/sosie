use sosie_core::limits::Limits;
use sosie_core::paint::decode_image;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static LIVE: Cell<i64> = const { Cell::new(0) };
    static PEAK: Cell<i64> = const { Cell::new(0) };
}

fn track(delta: i64) {
    let _ = LIVE.try_with(|live| {
        live.set(live.get() + delta);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(live.get())));
    });
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            track(layout.size() as i64);
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            track(layout.size() as i64);
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        track(-(layout.size() as i64));
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            track(new_size as i64 - layout.size() as i64);
        }
        p
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn png(w: u32, h: u32, color: png::ColorType, depth: png::BitDepth, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(color);
    enc.set_depth(depth);
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(data).unwrap();
    writer.finish().unwrap();
    out
}

fn noise(len: usize) -> Vec<u8> {
    let mut x: u32 = 0x9e37_79b9;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

fn peak_of(bytes: &[u8], max: u64) -> (bool, i64) {
    let limits = Limits {
        max_decoded_bytes: max,
        ..Limits::default()
    };
    LIVE.with(|l| l.set(0));
    PEAK.with(|p| p.set(0));
    let ok = decode_image(bytes, &limits).is_ok();
    (ok, PEAK.with(Cell::get))
}

#[test]
fn a_png_decode_stays_within_the_smallest_budget_it_accepts() {
    let cases = [
        (
            "zeros 512 rgba",
            png(
                512,
                512,
                png::ColorType::Rgba,
                png::BitDepth::Eight,
                &vec![0; 512 * 512 * 4],
            ),
        ),
        (
            "noise 512 rgba",
            png(
                512,
                512,
                png::ColorType::Rgba,
                png::BitDepth::Eight,
                &noise(512 * 512 * 4),
            ),
        ),
        (
            "noise 3000x40 rgb16",
            png(
                3000,
                40,
                png::ColorType::Rgb,
                png::BitDepth::Sixteen,
                &noise(3000 * 40 * 6),
            ),
        ),
        (
            "noise 1x4000 gray",
            png(
                1,
                4000,
                png::ColorType::Grayscale,
                png::BitDepth::Eight,
                &noise(4000),
            ),
        ),
    ];
    for (name, bytes) in cases {
        let (mut low, mut high) = (0u64, 64 << 20);
        assert!(peak_of(&bytes, high).0, "{name}: fails at {high} bytes");
        while high - low > 1 {
            let mid = low + (high - low) / 2;
            if peak_of(&bytes, mid).0 {
                high = mid;
            } else {
                low = mid;
            }
        }
        let (ok, peak) = peak_of(&bytes, high);
        assert!(ok, "{name}");
        println!("{name}: smallest budget {high} bytes, peak {peak} bytes");
        assert!(
            peak <= high as i64,
            "{name}: peak {peak} bytes exceeds the budget of {high} bytes"
        );
    }
}
