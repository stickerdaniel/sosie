use serde::Deserialize;
use sosie_core::{chart, encode, rasterize, Chart, Fonts, Format, Metric, Theme};
use std::error::Error;

#[derive(Deserialize)]
struct Input {
    title: Option<String>,
    metrics: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    name: String,
    unit: String,
    before: f64,
    after: f64,
    lower_is_better: bool,
}

const WIDTH: u32 = 978;
const DPR: f32 = 2.0;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (input, prefix, format) = match args.as_slice() {
        [input, prefix] => (input, prefix, Format::Webp),
        [input, prefix, flag, png] if flag == "--format" && png == "png" => {
            (input, prefix, Format::Png)
        }
        _ => return Err("usage: chart <metrics.json> <out-prefix> [--format png]".into()),
    };
    let input: Input = serde_json::from_slice(&std::fs::read(input)?)?;
    let metrics = input
        .metrics
        .into_iter()
        .map(|m| Metric {
            name: m.name,
            unit: m.unit,
            before: m.before,
            after: m.after,
            lower_is_better: m.lower_is_better,
        })
        .collect();
    let chart = Chart::new(input.title, metrics)?;
    let fonts = Fonts::new();
    for (theme, name) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
        let rendered = chart::render(&fonts, &chart, theme, WIDTH)?;
        let pixmap = rasterize(&fonts, &rendered.list, DPR, &Default::default())?;
        let path = format!("{prefix}-{name}.{}", format.extension());
        std::fs::write(&path, encode(&pixmap, format)?)?;
        println!("{path}");
    }
    Ok(())
}
