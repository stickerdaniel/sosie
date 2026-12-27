mod common;

use common::pools::{Off, Pools};
use common::{all_fonts, decode_png, json, paint_case, root, CaseBox, PaintCase};
use serde_json::json;
use sosie_core::{rasterize, Limits};
use std::collections::HashMap;
use std::path::PathBuf;

const DPR: f32 = 2.0;
const TEXT_STRATA: [&str; 3] = ["sans-prose", "mono-code", "emoji"];

fn goldens() -> Option<PathBuf> {
    let dir = std::env::var_os("SOSIE_GOLDENS")
        .map_or_else(|| root().join("target/goldens"), PathBuf::from);
    let paint = dir.join("synthetic-paint");
    if paint.is_dir() {
        return Some(paint);
    }
    assert!(
        std::env::var_os("CI").is_none(),
        "pixel bundle missing at {}: run tools/fetch-goldens.sh",
        paint.display()
    );
    None
}

#[test]
fn fractional_pre_and_case_backgrounds_stop_before_the_clip_edge() {
    let fonts = all_fonts();
    let cases: Vec<PaintCase> = json("tests/golden/synthetic/paint/cases-1.json");
    let case = cases
        .iter()
        .find(|c| c.id == "mono-code-dark-pre3")
        .unwrap();
    let (list, height) = paint_case(&fonts, case);
    assert_eq!(height, 134.25);
    let image = rasterize(&fonts, &list, DPR, &Limits::default()).unwrap();
    let colors = common::theme(&case.theme);
    let center = |y| image.pixel(image.width / 2, y).unwrap();
    assert_eq!(image.height, 270);
    assert_eq!(center(251), colors.pre);
    assert_eq!(center(252), colors.bg);
    assert_eq!(center(267), colors.bg);
    assert_eq!(center(268), sosie_core::Rgba::WHITE);
}

#[test]
fn text_and_fills_raster_within_the_limit_of_their_pool() {
    let Some(dir) = goldens() else {
        println!("pixel gate skipped: no bundle at target/goldens");
        return;
    };
    let dump = std::env::var_os("SOSIE_DUMP").map(PathBuf::from);
    let fonts = all_fonts();
    let limits = Limits::default();
    let mut pools = Pools::default();
    let mut size_mismatches = Vec::new();
    let mut text_fixtures = 0;
    for set in ["1", "2"] {
        let cases: Vec<PaintCase> = json(&format!("tests/golden/synthetic/paint/cases-{set}.json"));
        let box_list: Vec<CaseBox> =
            json(&format!("tests/golden/synthetic/paint/boxes-{set}.json"));
        let boxes: HashMap<String, CaseBox> =
            box_list.into_iter().map(|b| (b.id.clone(), b)).collect();
        let pngs = std::fs::read_dir(dir.join(set))
            .unwrap_or_else(|e| panic!("set-{set}: {e}"))
            .filter(|e| {
                e.as_ref()
                    .is_ok_and(|e| e.path().extension().is_some_and(|x| x == "png"))
            })
            .count();
        let ids: std::collections::HashSet<&str> = cases.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids.len(), cases.len(), "set-{set}: case ids repeat");
        assert_eq!(
            boxes.len(),
            cases.len(),
            "set-{set}: boxes and cases differ"
        );
        assert_eq!(pngs, cases.len(), "set-{set}: bundle PNGs and cases differ");
        for c in &cases {
            let key = format!("set-{set}/{}", c.id);
            let b = &boxes[&c.id];
            let (list, height) = paint_case(&fonts, c);
            let ours = (list.width, list.height, height);
            let chromium = (b.w, b.h, b.raw_h);
            if ours != chromium {
                size_mismatches.push(format!("{key}: ours {ours:?}, chromium {chromium:?}"));
            }
            let png = std::fs::read(dir.join(set).join(format!("{}.png", c.id)))
                .unwrap_or_else(|e| panic!("{key}: {e}"));
            let (cw, ch, expected) = decode_png(&png);
            let pm =
                rasterize(&fonts, &list, DPR, &limits).unwrap_or_else(|e| panic!("{key}: {e}"));
            assert_eq!((pm.width, pm.height), (cw, ch), "{key}: raster size");
            if let Some(d) = &dump {
                std::fs::create_dir_all(d.join(set)).expect("dump dir");
                std::fs::write(d.join(set).join(format!("{}.png", c.id)), pm.to_png())
                    .expect("dump");
            }
            let off = Off::between(&pm.rgba, &expected, &vec![false; (cw * ch) as usize]);
            pools.add(
                &c.stratum,
                &format!("pool/{}/{}", c.stratum, c.theme),
                &key,
                off,
            );
            if TEXT_STRATA.contains(&c.stratum.as_str()) {
                text_fixtures += 1;
            }
        }
    }
    pools.report("pixels.json", json!({ "sizes": size_mismatches }));
    assert!(
        size_mismatches.is_empty(),
        "surface sizes differ: {size_mismatches:#?}"
    );
    assert!(text_fixtures >= 50, "only {text_fixtures} text fixtures");
    assert_eq!(pools.len(), 8, "expected 8 pools of stratum and theme");
    pools.check();
    pools.check_spec("Pixels");
}
