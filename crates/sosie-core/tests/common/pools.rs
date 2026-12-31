use super::gates::{CAPTURE_LIMIT, POOL_LIMITS, STRICT_TOLERANCE, TOLERANCE};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Default)]
pub struct Off {
    pub gate: u64,
    pub strict: u64,
    pub pixels: u64,
}

impl Off {
    pub fn between(ours: &[u8], theirs: &[u8], mask: &[bool]) -> Off {
        let (gate, pixels) = count_off(ours, theirs, mask, TOLERANCE);
        let (strict, _) = count_off(ours, theirs, mask, STRICT_TOLERANCE);
        Off {
            gate,
            strict,
            pixels,
        }
    }

    pub fn ratio(self) -> f64 {
        self.gate as f64 / self.pixels.max(1) as f64
    }

    pub fn strict_ratio(self) -> f64 {
        self.strict as f64 / self.pixels.max(1) as f64
    }
}

pub fn count_off(ours: &[u8], theirs: &[u8], mask: &[bool], tolerance: u8) -> (u64, u64) {
    assert_eq!(ours.len(), theirs.len());
    let (ours, theirs) = (ours.as_chunks::<4>().0, theirs.as_chunks::<4>().0);
    let (mut off, mut counted) = (0, 0);
    for ((a, b), _) in ours
        .iter()
        .zip(theirs)
        .zip(mask)
        .filter(|(_, &masked)| !masked)
    {
        counted += 1;
        off += u64::from(a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > tolerance));
    }
    (off, counted)
}

struct Pool {
    limits: [f64; 2],
    captures: usize,
    off: Off,
    worst: (f64, String),
}

#[derive(Default)]
pub struct Pools {
    pools: BTreeMap<String, Pool>,
    captures: Vec<(String, f64)>,
}

impl Pools {
    pub fn add(&mut self, kind: &str, pool: &str, capture: &str, off: Off) {
        let (_, gate, strict) = *POOL_LIMITS
            .iter()
            .find(|(k, ..)| *k == kind)
            .unwrap_or_else(|| panic!("no limit for {kind}"));
        let pool = self.pools.entry(pool.to_string()).or_insert(Pool {
            limits: [gate, strict],
            captures: 0,
            off: Off::default(),
            worst: (0.0, "none".to_string()),
        });
        pool.captures += 1;
        pool.off.gate += off.gate;
        pool.off.strict += off.strict;
        pool.off.pixels += off.pixels;
        if off.ratio() > pool.worst.0 {
            pool.worst = (off.ratio(), capture.to_string());
        }
        self.captures.push((capture.to_string(), off.ratio()));
    }

    pub fn len(&self) -> usize {
        self.pools.len()
    }

    pub fn captures(&self) -> usize {
        self.captures.len()
    }

    pub fn report(&self, name: &str, more: Value) {
        let captures: BTreeMap<_, _> = self.captures.iter().cloned().collect();
        super::write_report(name, &json!({ "captures": captures, "more": more }));
        for (name, pool) in &self.pools {
            let Pool {
                limits, off, worst, ..
            } = pool;
            println!(
                "{name:44} gate {:.4} % strict {:.4} % worst {:.4} % ({}) limits {:.4} / {:.4} %",
                100.0 * off.ratio(),
                100.0 * off.strict_ratio(),
                100.0 * worst.0,
                worst.1,
                100.0 * limits[0],
                100.0 * limits[1]
            );
        }
        let mut sorted: Vec<_> = self.captures.iter().collect();
        sorted.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (capture, ratio) in sorted.iter().take(20) {
            println!("  {capture}: {:.4} %", 100.0 * ratio);
        }
    }

    pub fn check_spec(&self, section: &str) {
        let spec = String::from_utf8(super::read("SPEC.md")).unwrap();
        let (_, text) = spec.split_once(&format!("\n### {section}\n")).unwrap();
        let mut table: Vec<&str> = text
            .lines()
            .take_while(|line| !line.starts_with('#'))
            .filter(|line| line.starts_with('|') && line.contains(" % ("))
            .collect();
        table.sort_unstable();
        assert_eq!(
            table,
            self.rows(),
            "the table \"{section}\" of SPEC.md, left, against the measured values, right"
        );
    }

    fn rows(&self) -> Vec<String> {
        let mut rows: Vec<_> = self
            .pools
            .iter()
            .map(|(name, pool)| {
                let (_, name) = name.split_once('/').unwrap();
                let worst = &pool.worst.1;
                let variant = worst.rmatch_indices('/').nth(1).map_or(0, |(at, _)| at + 1);
                format!(
                    "| {} | {} | {:.4} / {:.4} % | {:.4} % ({}) |",
                    name.replace('/', " "),
                    pool.captures,
                    100.0 * pool.off.ratio(),
                    100.0 * pool.off.strict_ratio(),
                    100.0 * pool.worst.0,
                    &worst[variant..]
                )
            })
            .collect();
        rows.sort_unstable();
        rows
    }

    pub fn above(&self) -> Vec<String> {
        let pools = self.pools.iter().flat_map(|(name, p)| {
            let ratios = [p.off.ratio(), p.off.strict_ratio()];
            ratios
                .into_iter()
                .zip(p.limits)
                .map(move |(ratio, limit)| (name, ratio, limit))
        });
        let captures = self.captures.iter().map(|(c, r)| (c, *r, CAPTURE_LIMIT));
        pools
            .chain(captures)
            .filter(|(_, ratio, limit)| ratio > limit)
            .map(|(name, ratio, limit)| {
                format!("{name}: {:.4} % of {:.4} %", 100.0 * ratio, 100.0 * limit)
            })
            .collect()
    }

    pub fn check(&self) {
        let above = self.above();
        assert!(above.is_empty(), "above the limit: {above:#?}");
    }
}
