mod common;

use base64::{prelude::BASE64_STANDARD as BASE64, Engine as _};
use common::{all_fonts, decode_png, read, svg_file, with_packs};
use cpu_time::ThreadTime;
use sosie_core::github::markdown::Options;
use sosie_core::github::media::{Fetched, Media};
use sosie_core::github::{render_markdown, Rendered, WarningCode};
use sosie_core::{rasterize, Fonts, Item, Pack, Theme};

const MAX_MEAN: f64 = 0.6;
const MAX_FAR_SHARE: f64 = 0.003;

const FIXTURES: [&str; 22] = [
    "actions",
    "actions-checkout",
    "codecov-badge",
    "codecov-tree",
    "colors",
    "crisp",
    "filters",
    "foreign-text",
    "letter-spacing",
    "nested",
    "patterns",
    "rtd",
    "shapes",
    "shields-flat-square",
    "shields-ftb",
    "shields-link",
    "shields-logo",
    "shields-plastic",
    "shields-social",
    "stretched-text",
    "text-runs",
    "web-fonts",
];

fn rendered(fonts: &Fonts, svg: &[u8], attrs: &str, dpr: f32, theme: Theme) -> Rendered {
    let url = "https://camo.githubusercontent.com/badge";
    let html = format!(
        "<p dir=\"auto\"><img {attrs} src=\"{url}\" alt=\"badge\" style=\"max-width: 100%;\"></p>"
    );
    let opts = Options {
        dpr,
        media: Media::new([(url.to_string(), Fetched::Loaded(svg_file(svg)))]),
        ..Options::new(800.0, theme)
    };
    let out = render_markdown(fonts, &html, &opts).unwrap_or_else(|e| panic!("{e}"));
    let mut warnings = out.report.warnings.iter();
    let invalid = warnings.find(|w| w.code == WarningCode::InvalidSvg);
    assert_eq!(invalid, None, "an SVG of a test is valid XML");
    out
}

fn render(fonts: &Fonts, svg: &[u8]) -> Rendered {
    rendered(fonts, svg, "", 2.0, Theme::Light)
}

fn drawn(out: &Rendered) -> Option<sosie_core::Rect> {
    out.list.items.iter().find_map(|i| match i {
        Item::Image { rect, .. } => Some(*rect),
        _ => None,
    })
}

fn image(fonts: &Fonts, svg: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    shot(fonts, svg, 2.0, Theme::Light)
}

type Shot = (u32, u32, Vec<u8>);

fn shot(fonts: &Fonts, svg: &[u8], dpr: f32, theme: Theme) -> Option<Shot> {
    sized(fonts, svg, "", dpr, theme)
}

fn sized(fonts: &Fonts, svg: &[u8], attrs: &str, dpr: f32, theme: Theme) -> Option<Shot> {
    let out = rendered(fonts, svg, attrs, dpr, theme);
    let rect = drawn(&out)?;
    let pm = rasterize(fonts, &out.list, dpr, &Default::default()).expect("raster");
    let (x, y) = ((rect.x * dpr).round() as u32, (rect.y * dpr).round() as u32);
    let (w, h) = ((rect.w * dpr).round() as u32, (rect.h * dpr).round() as u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for row in y..y + h {
        let at = ((row * pm.width + x) * 4) as usize;
        rgba.extend_from_slice(&pm.rgba[at..at + (w * 4) as usize]);
    }
    Some((w, h, rgba))
}

fn missing(out: &Rendered) -> bool {
    out.report
        .warnings
        .iter()
        .any(|w| w.code == WarningCode::MissingMedia)
}

#[test]
fn svg_images_draw_like_chromium() {
    let fonts = all_fonts();
    let mut failures = Vec::new();
    for (name, dpr, theme) in FIXTURES.iter().flat_map(|&name| {
        [1.0, 2.0]
            .into_iter()
            .flat_map(move |dpr| [Theme::Light, Theme::Dark].map(|theme| (name, dpr, theme)))
    }) {
        let svg = read(&format!("tests/fixtures/svg/{name}.svg"));
        let shade = match theme {
            Theme::Light => "light",
            Theme::Dark => "dark",
        };
        let name = format!("{name}-{dpr}x-{shade}");
        let (cw, ch, chromium) =
            decode_png(&read(&format!("tests/fixtures/svg/chromium/{name}.png")));
        let Some((w, h, ours)) = shot(&fonts, &svg, dpr, theme) else {
            failures.push(format!("{name}: not drawn"));
            continue;
        };
        if (w, h) != (cw, ch) {
            failures.push(format!("{name}: {w}x{h} px, Chromium {cw}x{ch} px"));
            continue;
        }
        let (mut sum, mut far, mut n) = (0u64, 0u64, 0u64);
        for (a, b) in ours
            .as_chunks::<4>()
            .0
            .iter()
            .zip(chromium.as_chunks::<4>().0)
        {
            let d = (0..3)
                .map(|k| a[k].abs_diff(b[k]) as u64)
                .max()
                .unwrap_or(0);
            sum += (0..3).map(|k| a[k].abs_diff(b[k]) as u64).sum::<u64>();
            far += u64::from(d > 32);
            n += 1;
        }
        let mean = sum as f64 / (3 * n) as f64;
        let share = far as f64 / n as f64;
        println!("{name}: mean {mean:.3}, share over 32 {share:.4}");
        if mean > MAX_MEAN || share > MAX_FAR_SHARE {
            failures.push(format!("{name}: mean {mean:.3}, share over 32 {share:.4}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn emoji_in_svg_text_are_those_of_chromium() {
    every_channel_is_within(1, "emoji");
}

fn off_from_chromium(name: &str, mut each: impl FnMut(&str, u32, u32, &[u8])) {
    let fonts = all_fonts();
    let svg = read(&format!("tests/fixtures/svg/{name}.svg"));
    for dpr in [1, 2] {
        for (theme, shade) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
            let name = format!("{name}-{dpr}x-{shade}");
            let path = format!("tests/fixtures/svg/chromium/{name}.png");
            let (cw, ch, chromium) = decode_png(&read(&path));
            let (w, h, ours) = shot(&fonts, &svg, dpr as f32, theme).unwrap();
            assert_eq!((w, h), (cw, ch), "{name}");
            let pairs = ours
                .as_chunks::<4>()
                .0
                .iter()
                .zip(chromium.as_chunks::<4>().0);
            let off: Vec<u8> = pairs
                .map(|(a, b)| (0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap())
                .collect();
            each(&name, dpr, w, &off);
        }
    }
}

#[test]
fn svg_shapes_have_the_edges_of_chromium() {
    off_from_chromium("edges", |name, _, _, off| {
        let most = off.iter().max().unwrap();
        assert!(*most <= 2, "{name}: {most} levels");
    });
}

#[test]
fn shapes_across_the_edge_of_their_svg_are_those_of_chromium() {
    few_pixels_are_over_8_levels("cuts");
}

#[test]
fn svg_shapes_are_filled_like_those_of_chromium() {
    off_from_chromium("fills", |name, _, _, off| {
        let most = off.iter().max().unwrap();
        assert!(*most <= 4, "{name}: {most} levels");
    });
}

#[test]
fn thin_lines_in_an_svg_are_those_of_chromium() {
    off_from_chromium("thin", |name, _, _, off| {
        let most = off.iter().max().unwrap();
        assert!(*most <= 5, "{name}: {most} levels");
    });
}

#[test]
fn thin_strokes_in_every_color_are_those_of_chromium() {
    off_from_chromium("thin-strokes", |name, _, _, off| {
        let other = off.iter().filter(|off| **off > 0).count();
        assert!(other <= 8, "{name}: {other} other px");
    });
}

fn few_pixels_are_over_8_levels(fixture: &str) {
    off_from_chromium(fixture, |name, _, _, off| {
        let far = off.iter().filter(|off| **off > 8).count();
        assert!(far * 3000 <= off.len(), "{name}: {far} px over 8 levels");
    });
}

fn every_channel_is_within(levels: u8, fixture: &str) {
    off_from_chromium(fixture, |name, _, _, off| {
        let most = off.iter().max().unwrap();
        assert!(*most <= levels, "{name}: {most} levels");
    });
}

#[test]
fn effects_on_a_use_come_after_its_x_and_y() {
    every_channel_is_within(3, "uses");
}

#[test]
fn raster_images_in_an_svg_are_those_of_chromium() {
    every_channel_is_within(2, "pictures");
}

#[test]
fn bars_under_a_soft_clip_are_those_of_chromium() {
    every_channel_is_within(2, "bars");
}

#[test]
fn lengths_in_every_unit_and_function_are_those_of_chromium() {
    every_channel_is_within(3, "measures");
}

#[test]
fn an_invalid_or_a_negative_radius_is_that_of_chromium() {
    every_channel_is_within(3, "radii");
}

#[test]
fn gradients_with_two_circles_or_no_length_are_those_of_chromium() {
    every_channel_is_within(3, "cones");
}

#[test]
fn an_opacity_with_a_function_is_that_of_chromium() {
    every_channel_is_within(3, "alphas");
}

#[test]
fn an_inner_svg_with_a_negative_side_is_as_large_as_in_chromium() {
    every_channel_is_within(3, "sizes");
}

#[test]
fn a_transform_between_unlike_lists_is_that_of_chromium() {
    every_channel_is_within(3, "mixes");
}

#[test]
fn rules_for_a_color_scheme_are_those_of_chromium() {
    every_channel_is_within(1, "scheme");
}

#[test]
fn a_pair_of_colors_shows_the_one_that_chromium_takes() {
    every_channel_is_within(1, "color-pairs");
}

#[test]
fn a_line_has_its_markers_where_chromium_draws_them() {
    every_channel_is_within(8, "markers");
}

#[test]
fn important_declarations_win_as_in_chromium() {
    every_channel_is_within(1, "important");
}

#[test]
fn bars_in_a_layer_with_soft_edges_are_those_of_chromium() {
    every_channel_is_within(2, "soft-layers");
}

#[test]
fn right_to_left_text_is_that_of_chromium() {
    off_from_chromium("right-to-left", |name, _, _, off| {
        let far = off.iter().filter(|off| **off > 4).count();
        assert!(far <= 2, "{name}: {far} px over 4 levels");
    });
}

#[test]
fn effects_on_a_part_of_a_text_are_those_of_chromium() {
    every_channel_is_within(3, "text-parts");
}

#[test]
fn letters_of_a_text_are_in_the_order_of_chromium() {
    every_channel_is_within(4, "letter-order");
}

#[test]
fn a_broken_image_in_an_svg_has_the_icon_of_chromium() {
    every_channel_is_within(2, "broken-images");
}

#[test]
fn a_filter_that_changes_no_color_cuts_its_shape() {
    every_channel_is_within(2, "idle-filters");
}

#[test]
fn a_turned_filter_region_cuts_along_its_sides() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><filter id="f" x="0" y="0" width=".5" height="1"><feColorMatrix/></filter><path d="M20 20h60v60H20z" filter="url(#f)" transform="rotate(45 50 50)"/></svg>"##;
    let (width, _, pixels) = image(&Fonts::new(), svg.as_bytes()).unwrap();
    let red = |at: u32| pixels[((at * width + at) * 4) as usize];
    assert_eq!([red(78), red(122)], [0, 255]);
}

#[test]
fn clips_in_an_svg_are_those_of_chromium() {
    every_channel_is_within(3, "windows");
}

#[test]
fn a_text_keeps_its_spaces_as_in_chromium() {
    every_channel_is_within(2, "kept-spaces");
}

#[test]
fn a_clip_path_is_cut_at_its_own_box_as_in_chromium() {
    every_channel_is_within(2, "clip-frames");
}

#[test]
fn a_basic_shape_cuts_an_element_as_in_chromium() {
    every_channel_is_within(2, "basic-shapes");
}

#[test]
fn an_inner_svg_with_a_clip_has_the_cuts_of_chromium() {
    every_channel_is_within(3, "viewports");
}

#[test]
fn a_clip_with_text_cuts_a_group_once() {
    few_pixels_are_over_8_levels("text-clips");
}

#[test]
fn masks_and_clips_inherit_where_they_stand() {
    few_pixels_are_over_8_levels("own-place");
}

#[test]
fn shapes_fade_at_the_edges_of_their_mask() {
    every_channel_is_within(4, "mask-edges");
}

#[test]
fn texts_in_a_definition_have_the_scale_of_its_place() {
    every_channel_is_within(4, "own-scale");
}

#[test]
fn percentages_in_a_definition_are_those_of_its_own_place() {
    every_channel_is_within(4, "own-percent");
}

#[test]
fn a_clip_is_cut_by_the_clips_on_it_and_on_its_shapes() {
    every_channel_is_within(3, "nested-clips");
}

#[test]
fn clips_in_shares_of_a_shape_move_like_those_of_chromium() {
    every_channel_is_within(8, "shares");
}

#[test]
fn layer_blurs_of_figma_are_those_of_chromium() {
    every_channel_is_within(4, "layer-blurs");
}

#[test]
fn an_inner_svg_is_cut_only_where_chromium_cuts_it() {
    every_channel_is_within(2, "overflow");
}

#[test]
fn boxes_of_svg_texts_are_those_of_chromium() {
    every_channel_is_within(5, "text-boxes");
}

#[test]
fn a_cut_jpeg_in_an_svg_has_the_rows_of_chromium() {
    every_channel_is_within(1, "arrived");
}

#[test]
fn groups_in_an_svg_are_those_of_chromium() {
    every_channel_is_within(4, "groups");
}

#[test]
fn layers_in_an_svg_are_those_of_chromium() {
    every_channel_is_within(6, "layers");
}

#[test]
fn an_svg_has_room_for_many_small_layers() {
    let fonts = Fonts::new();
    let shapes = r#"<path d="M9 9h9v9z"/><path d="M12 9h9v9z"/>"#;
    let mask = r##"<mask id="m"><path d="M0 0h40v40H0z" fill="#fff"/></mask>"##;
    for layer in [r#"opacity=".9""#, r#"mask="url(#m)""#] {
        let groups = format!("<g {layer}>{shapes}</g>").repeat(2_000);
        let svg = format!(r#"<svg width="400" height="400">{mask}{groups}</svg>"#);
        let drawn = shot(&fonts, svg.as_bytes(), 1.0, Theme::Light);
        assert!(drawn.is_some(), "{layer}");
    }
}

#[test]
fn an_svg_has_room_for_many_clips_and_masks() {
    let fonts = Fonts::new();
    for (tag, property) in [("clipPath", "clip-path"), ("mask", "mask")] {
        let own = |id| format!(r##"<{tag} id="c{id}"><path d="M1 1h9v9z" fill="#fff"/></{tag}>"##);
        let user = |id| format!(r##"<path {property}="url(#c{id})" d="M1 1h9v9z"/>"##);
        for count in [1, 8_000] {
            let own: String = (0..count).map(own).collect();
            let users: String = (0..8_000).map(|n| user(n % count)).collect();
            let svg = format!(r#"<svg width="20" height="20">{own}{users}</svg>"#);
            let drawn = shot(&fonts, svg.as_bytes(), 1.0, Theme::Light);
            assert!(drawn.is_some(), "{count} {tag}");
        }
    }
}

#[test]
fn nested_groups_and_images_in_an_svg_are_those_of_chromium() {
    every_channel_is_within(1, "matrices");
}

#[test]
fn number_lists_without_spaces_or_with_a_broken_part_are_those_of_chromium() {
    every_channel_is_within(1, "points");
}

#[test]
fn mirrored_curves_in_an_svg_are_those_of_chromium() {
    every_channel_is_within(1, "mirrors");
}

#[test]
fn transforms_and_view_boxes_without_spaces_or_with_a_broken_part_are_those_of_chromium() {
    every_channel_is_within(1, "transforms");
}

#[test]
fn translates_before_a_rotation_in_an_svg_are_those_of_chromium() {
    every_channel_is_within(1, "origins");
}

#[test]
fn groups_turned_in_their_own_box_are_those_of_chromium() {
    every_channel_is_within(2, "unions");
}

#[test]
fn an_image_with_a_transform_on_its_outer_element_is_that_of_chromium() {
    few_pixels_are_over_8_levels("outers");
}

#[test]
fn a_noise_filter_in_a_clip_is_that_of_chromium() {
    few_pixels_are_over_8_levels("shakes");
}

#[test]
fn a_clip_leaves_the_pixels_of_a_group_inside_it() {
    let fonts = Fonts::new();
    let draw = |effect: &str, clip: &str| {
        let svg = format!(
            r##"<svg width="80" height="60"><clipPath id="c"><path d="M23 17H61V44H23z"/></clipPath><mask id="m" maskUnits="userSpaceOnUse" x="19" y="12" width="33" height="29" maskContentUnits="objectBoundingBox"><path d="M0 0H.5V1H0z" fill="#fff"/><path d="M.5 0H1V.7H.5z" fill="#777"/></mask><filter id="b"><feGaussianBlur stdDeviation="3 5"/></filter><filter id="g"><feGaussianBlur stdDeviation="4" result="b"/><feMerge><feMergeNode in="b"/><feMergeNode in="SourceGraphic"/></feMerge></filter><filter id="s"><feTurbulence type="fractalNoise" baseFrequency=".05" result="a"/><feDisplacementMap in="SourceGraphic" in2="a" scale="20" xChannelSelector="R" yChannelSelector="G"/></filter><g {clip}><g {effect}><path d="M9 6H40V31H9z" fill="#0969da"/><path d="M37 25H70V52H37z" fill="#cf222e"/></g></g></svg>"##
        );
        shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).unwrap().2
    };
    for effect in [
        r#"opacity=".6""#,
        r##"mask="url(#m)""##,
        r##"filter="url(#b)""##,
        r##"filter="url(#g)""##,
        r##"filter="url(#s)""##,
    ] {
        let (free, cut) = (draw(effect, ""), draw(effect, r##"clip-path="url(#c)""##));
        for (at, (free, cut)) in free.chunks(4).zip(cut.chunks(4)).enumerate() {
            let (x, y) = (at % 80, at / 80);
            let inside = (23..61).contains(&x) && (17..44).contains(&y);
            let expected = if inside { free } else { &[255; 4] };
            assert_eq!(cut, expected, "{effect} at {x} {y}");
        }
    }
}

#[test]
fn a_blur_has_the_part_of_its_shape_past_the_edges() {
    every_channel_is_within(2, "blurs");
}

#[test]
fn a_blur_turns_with_its_shape_as_in_chromium() {
    every_channel_is_within(3, "turned-blurs");
}

#[test]
fn a_blur_is_the_same_in_a_region_of_any_size_around_the_image() {
    let fonts = Fonts::new();
    let draw = |start: &str, side: &str| {
        let svg = format!(
            r##"<svg width="60" height="40"><filter id="f" filterUnits="userSpaceOnUse" x="{start}" y="{start}" width="{side}" height="{side}"><feGaussianBlur stdDeviation="3"/></filter><path d="M10 10H40V25H10z" fill="#0969da" filter="url(#f)"/></svg>"##
        );
        shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).unwrap().2
    };
    let near = draw("-90", "300");
    assert!(near.iter().any(|&v| v < 128));
    assert!(near == draw("-50", "9e9"));
}

#[test]
fn a_mask_without_a_region_hides_its_element() {
    let fonts = Fonts::new();
    let empty = |mask: &str, shape: &str| {
        let svg = format!(
            r##"<svg width="60" height="40"><mask id="m" {mask}><path d="M0 0H60V40H0" fill="#fff"/></mask><path d="{shape}" stroke="red" stroke-width="12" mask="url(#m)"/></svg>"##
        );
        let (_, _, rgba) = shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).unwrap();
        rgba.iter().all(|&v| v == 255)
    };
    let (line, block) = ("M10 20H50", "M10 10H50V30H10z");
    assert!(!empty("", block));
    assert!(empty(r#"width="0""#, block));
    assert!(empty("", line));
    let user = r#"maskUnits="userSpaceOnUse" width="60" height="40""#;
    assert!(!empty(user, line));
}

#[test]
fn turned_photos_in_an_svg_are_those_of_chromium() {
    every_channel_is_within(3, "turned");
}

#[test]
fn the_tiles_of_a_pattern_are_those_of_chromium() {
    every_channel_is_within(1, "tiles");
}

#[test]
fn layers_in_a_pattern_are_those_of_chromium() {
    every_channel_is_within(1, "tile-layers");
}

#[test]
fn skewed_patterns_are_those_of_chromium() {
    every_channel_is_within(3, "skews");
}

#[test]
fn a_pattern_has_the_same_tiles_before_its_first_one() {
    let fonts = Fonts::new();
    let draw = |side: &str, start: &str| {
        let svg = format!(
            r#"<svg width="90" height="90"><pattern id="p" x="{start}" y="{start}" width="{side}" height="{side}" patternUnits="userSpaceOnUse"><path d="M2 3H15L7 17z" fill="red"/></pattern><path d="M0 0H90V90H0" fill="url(#p)"/></svg>"#
        );
        shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).unwrap().2
    };
    for (side, start) in [("20", "60"), ("20.3", "60.9")] {
        let pairs = draw(side, "0").into_iter().zip(draw(side, start));
        let off = pairs.map(|(a, b)| a.abs_diff(b)).max();
        assert!(off <= Some(1), "{side}: {off:?} levels");
    }
}

#[test]
fn a_tile_wider_than_the_whole_numbers_of_f32_draws_its_last_column() {
    let svg = br#"<svg width="30" height="8"><pattern id="p" x="9" width="20000000" height=".01" patternUnits="userSpaceOnUse"><path d="M0 0H20000000V1H0" fill="red"/></pattern><path d="M0 0H30V8H0" fill="url(#p)"/></svg>"#;
    let (w, _, rgba) = shot(&Fonts::new(), svg, 1.0, Theme::Light).unwrap();
    assert_eq!(rgba[..w as usize * 4], [255, 0, 0, 255].repeat(w as usize));
}

#[test]
fn a_raster_image_a_hair_beside_a_pixel_looks_like_one_on_it() {
    let fonts = Fonts::new();
    let picture = small_png(9, 9);
    let draw = |at: &str| {
        let svg = format!(
            r#"<svg width="30" height="30"><image x="{at}" y="{at}" width="18" height="18" href="data:image/png;base64,{picture}"/></svg>"#
        );
        shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).unwrap().2
    };
    let on = draw("4");
    for at in ["3.9999998", "4.0000005"] {
        let beside = draw(at);
        let off = beside.iter().zip(&on).map(|(a, b)| a.abs_diff(*b));
        assert!(off.max().unwrap() <= 255 / 15, "{at}");
    }
}

#[test]
fn round_shapes_in_an_svg_are_those_of_chromium() {
    off_from_chromium("rounds", |name, _, _, off| {
        let most = off.iter().max().unwrap();
        assert!(*most <= 1, "{name}: {most} levels");
    });
}

#[test]
fn arcs_in_an_svg_are_those_of_chromium() {
    every_channel_is_within(2, "arcs");
}

#[test]
fn half_circles_in_an_svg_are_those_of_chromium() {
    every_channel_is_within(1, "halves");
}

#[test]
fn lengths_of_svg_strokes_are_those_of_chromium() {
    every_channel_is_within(2, "dashes");
}

#[test]
fn strokes_in_an_svg_are_those_of_chromium() {
    off_from_chromium("strokes", |name, _, _, off| {
        let most = off.iter().max().unwrap();
        assert!(*most <= 5, "{name}: {most} levels");
    });
}

#[test]
fn a_thin_line_beside_the_image_counts_for_the_work_of_its_svg() {
    let fonts = Fonts::new();
    let drawn = |turns: usize, paint: &str| {
        let svg = format!(
            r##"<svg width="700" height="40"><linearGradient id="g" gradientUnits="userSpaceOnUse" x2="700"><stop stop-color="red"/><stop offset="1"/></linearGradient><path d="M0 -.9{}" fill="none" stroke="{paint}" stroke-width=".5"/></svg>"##,
            "H700H0".repeat(turns)
        );
        shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).is_some()
    };
    assert!(drawn(11_000, "url(#g)"));
    assert!(!drawn(13_000, "url(#g)"));
    assert!(drawn(13_000, "red"));
}

#[test]
fn a_thin_line_with_a_point_past_the_numbers_of_an_svg_leaves_the_others() {
    let fonts = all_fonts();
    let draw = |far: &str| {
        let svg = format!(
            r##"<svg width="30" height="30" fill="none" stroke="#000"><path d="M3 5L28 21"/><path d="{far}" stroke="red"/></svg>"##
        );
        shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).unwrap().2
    };
    for far in [
        "M0 0Q3e38 3e38 -3e38 9",
        "M0 0Q-3e38 3e38 9 9",
        "M0 0C3e38 3e38 -3e38 3e38 9 9",
        "M0 0C3e38 -3e38 -3e38 3e38 3e38 9",
        "M-3e38 -3e38L3e38 3e38",
        "M3e38 0L-3e38 0Z",
    ] {
        let dark = |px: &[u8]| px.as_chunks::<4>().0.iter().filter(|p| p[0] < 99).count();
        assert!(dark(&draw(far)) >= 20, "{far}");
    }
}

#[test]
fn a_shape_across_an_edge_is_the_same_open_and_closed() {
    let fonts = all_fonts();
    let draw = |d: &str| {
        let svg = format!(r#"<svg width="30" height="30"><path d="{d}"/></svg>"#);
        shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).unwrap().2
    };
    let shape = "M-9 22L19 -8L38 17";
    assert_eq!(draw(shape), draw(&format!("{shape}Z")));
    let two = |end: &str| draw(&format!("{shape}{end}M3 3H9V9Z"));
    assert_eq!(two(""), two("Z"));
}

#[test]
fn svg_letters_are_those_of_chromium() {
    off_from_chromium("letters", |name, _, _, off| {
        let far = off.iter().filter(|off| **off > 8).count();
        assert!(far * 2000 <= off.len(), "{name}: {far} px over 8 levels");
    });
}

#[test]
fn letters_of_a_text_with_a_length_are_where_chromium_has_them() {
    off_from_chromium("lengths", |name, _, _, off| {
        let far = off.iter().filter(|off| **off > 8).count();
        assert!(far * 4000 <= off.len(), "{name}: {far} px over 8 levels");
    });
}

#[test]
fn text_that_chromium_draws_the_same_has_the_same_pixels() {
    let fonts = all_fonts();
    let draw = |body: &str| {
        let svg = format!(r#"<svg width="60" height="60">{body}</svg>"#);
        shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).unwrap().2
    };
    let text = |attrs: &str| format!(r#"<text font-size="16" {attrs}>dog</text>"#);
    let at = |x: f32, y: f32, turn: &str| {
        draw(&text(&format!(r#"transform="translate({x} {y}) {turn}""#)))
    };
    let turned = "rotate(-90)";
    assert_eq!(at(24.0, 50.0, turned), at(24.4, 50.0, turned));
    assert_ne!(at(24.0, 50.0, turned), at(24.6, 50.0, turned));
    assert_ne!(at(24.0, 50.0, turned), at(24.0, 50.3, turned));
    assert_eq!(at(9.0, 24.0, ""), at(9.0, 24.4, ""));
    assert_ne!(at(9.0, 24.0, ""), at(9.0, 24.6, ""));
    assert_ne!(at(9.0, 24.0, ""), at(9.3, 24.0, ""));

    let gradient = |first: &str| {
        let fill = text(r#"y="24" fill="url(#g)""#);
        draw(&format!(
            r##"<linearGradient id="g">{first}<stop offset=".4" stop-color="#000"/><stop offset="1" stop-color="#fff"/></linearGradient>{fill}"##
        ))
    };
    assert_eq!(gradient(""), gradient(r##"<stop stop-color="#000"/>"##));

    let clip = format!("<clipPath id=\"c\">{}</clipPath>", text(r#"y="24""#));
    let clipped = format!(r##"{clip}<rect width="60" height="60" clip-path="url(#c)"/>"##);
    assert_eq!(draw(&clipped), draw(&text(r#"y="24""#)));

    let thin = text(r#"y="24" stroke="red""#);
    let thick = text(r#"y="24" stroke="red" stroke-width="3""#);
    assert_ne!(
        draw(&format!("{thin}{thick}")),
        draw(&format!("{thin}{thin}"))
    );
}

#[test]
fn a_letter_in_a_clip_is_the_same_at_the_edge_of_the_image() {
    let fonts = all_fonts();
    let clipped = |x: i32, y: i32| -> Vec<u8> {
        let draw = |shape: &str| {
            let svg = format!(
                r##"<svg width="60" height="60"><clipPath id="c"><text x="{x}" y="{y}" font-size="40">l</text></clipPath><g clip-path="url(#c)">{shape}</g></svg>"##
            );
            shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).unwrap().2
        };
        let (left, top) = (x, y - 31);
        let small = format!(r#"<path d="M{left} {top}h20v32h-20z"/>"#);
        let whole = draw(r#"<rect width="60" height="60"/>"#);
        assert_eq!(draw(&small), whole, "{x}, {y}");
        whole
    };
    let inside = clipped(20, 45);
    assert!(inside.as_chunks::<4>().0.iter().any(|p| p[0] < 99));
    for (dx, dy) in [
        (-26, 0),
        (34, 0),
        (0, -30),
        (0, 40),
        (-26, 40),
        (-70, 0),
        (0, 90),
    ] {
        let moved = clipped(20 + dx, 45 + dy);
        for (i, px) in moved.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i as i32 % 60 - dx, i as i32 / 60 - dy);
            if (0..60).contains(&x) && (0..60).contains(&y) {
                let at = (y * 60 + x) as usize * 4;
                assert_eq!(px[..], inside[at..at + 4], "{dx}, {dy}: {x}, {y}");
            }
        }
    }
}

#[test]
fn a_letter_counts_once_at_the_same_size_and_each_time_above_it() {
    let fonts = all_fonts();
    let zigzag = read("tests/fixtures/svg/zigzag.woff");
    let many = |size: u32, attrs: &str| {
        let text = format!(r#"<text x="900" font-size="{size}" {attrs}>A</text>"#);
        with_font(&zigzag, "", &text.repeat(400))
    };
    for attrs in ["", r#"font-weight="700""#, r#"stroke="red""#] {
        assert!(!refused_soon(&fonts, &many(20, attrs)), "{attrs}");
        assert!(refused_soon(&fonts, &many(300, attrs)), "{attrs}");
    }
}

#[test]
fn the_box_of_a_long_text_takes_as_long_as_the_text() {
    let fonts = all_fonts();
    let zigzag = read("tests/fixtures/svg/zigzag.woff");
    let time = |fill: &str| {
        let gradient = r##"<linearGradient id="g"><stop stop-color="#f00"/></linearGradient>"##;
        let text = "A".repeat(9_000);
        let text = format!(r#"{gradient}<text y="20" font-size=".01" fill="{fill}">{text}</text>"#);
        let svg = with_font(&zigzag, "", &text);
        let least = (0..3).map(|_| {
            let start = ThreadTime::now();
            assert!(!refused_soon(&fonts, &svg));
            start.elapsed()
        });
        least.min().unwrap()
    };
    let (plain, boxed) = (time("red"), time("url(#g)"));
    assert!(boxed < 4 * plain, "{plain:?} {boxed:?}");
}

#[test]
fn svg_colors_match_chromium() {
    const MAX_OFF: u8 = 6;
    let fonts = Fonts::new();
    let svg = read("tests/fixtures/svg/colors.svg");
    for (dpr, theme, name) in [
        (1.0, Theme::Light, "1x-light"),
        (1.0, Theme::Dark, "1x-dark"),
        (2.0, Theme::Light, "2x-light"),
        (2.0, Theme::Dark, "2x-dark"),
    ] {
        let path = format!("tests/fixtures/svg/chromium/colors-{name}.png");
        let (w, h, chromium) = decode_png(&read(&path));
        let (ow, oh, ours) = shot(&fonts, &svg, dpr, theme).expect("the colors draw");
        assert_eq!((ow, oh), (w, h), "{name}");
        let off = (0..ours.len()).filter(|&i| ours[i].abs_diff(chromium[i]) > MAX_OFF);
        let at: Vec<(usize, usize)> = off
            .map(|i| ((i / 4) % w as usize, i / 4 / w as usize))
            .collect();
        assert!(at.is_empty(), "{name}: {} px, first {:?}", at.len(), at[0]);
    }
}

fn unread(fonts: &Fonts, body: &str) -> (Vec<String>, Vec<u8>) {
    let svg = format!(r#"<svg width="20" height="20">{body}</svg>"#);
    let out = render(fonts, svg.as_bytes());
    let elements = out
        .report
        .warnings
        .iter()
        .filter(|w| w.code == WarningCode::UnsupportedElement)
        .map(|w| w.element.clone())
        .collect();
    (elements, image(fonts, svg.as_bytes()).expect("drawn").2)
}

#[test]
fn a_color_sosie_cannot_read_adds_a_warning() {
    let fonts = Fonts::new();
    let green = unread(&fonts, r##"<rect width="20" height="20" fill="#1a7f37"/>"##).1;
    let nested = BASE64.encode(svg_file(
        br#"<svg width="20" height="20"><rect width="20" height="20" style="fill:#1a7f37;fill:color(xyz 0 1 0)"/></svg>"#,
    ));
    for (body, warnings) in [
        (
            r##"<rect width="20" height="20" style="fill:#1a7f37;fill:color(a98-rgb 0 1 0)"/>"##.to_string(),
            vec!["svg[fill]"],
        ),
        (
            r##"<style>.a{fill:#1a7f37;fill:color-mix(in srgb, red, blue)}</style><rect class="a" width="20" height="20"/>"##.to_string(),
            vec!["svg[fill]"],
        ),
        (
            r##"<path d="M0 10H20" stroke-width="20" style="stroke:#1a7f37;stroke:contrast-color(red)"/>"##.to_string(),
            vec!["svg[stroke]"],
        ),
        (
            r##"<linearGradient id="g"><stop style="stop-color:#1a7f37;stop-color:oklch(from red l c h)"/></linearGradient><rect width="20" height="20" fill="url(#g)"/>"##.to_string(),
            vec!["svg[stop-color]"],
        ),
        (
            r##"<g style="color:#1a7f37;color:color-mix(in srgb, red, blue)"><rect width="20" height="20" fill="currentColor"/></g>"##.to_string(),
            vec!["svg[color]"],
        ),
        (
            r##"<filter id="f" x="0" y="0" width="1" height="1" color-interpolation-filters="sRGB"><feFlood style="flood-color:#1a7f37;flood-color:color-mix(in srgb, red, blue)"/></filter><rect width="20" height="20" filter="url(#f)"/>"##.to_string(),
            vec!["svg[flood-color]"],
        ),
        (
            r##"<filter id="f" x="0" y="0" width="1" height="1" color-interpolation-filters="sRGB"><feFlood style="flood-color:light-dark(#1a7f37,red);flood-color:light-dark(red,none)"/></filter><rect width="20" height="20" filter="url(#f)"/>"##.to_string(),
            vec![],
        ),
        (
            format!(r#"<image width="20" height="20" href="data:image/svg+xml;base64,{nested}"/>"#),
            vec!["svg[fill]"],
        ),
        (
            r##"<rect width="20" height="20" style="fill:var(--x);fill:#1a7f37"/>"##.to_string(),
            vec![],
        ),
        (
            r##"<rect width="20" height="20" style="fill:#1a7f37;fill:color(display-p3 1 0)"/>"##.to_string(),
            vec![],
        ),
        (
            r##"<linearGradient id="g"><stop stop-color="#1a7f37" style="stop-color:none"/></linearGradient><rect width="20" height="20" fill="url(#g)"/>"##.to_string(),
            vec![],
        ),
        (
            r##"<g color="#1a7f37" style="color:url(#g)"><rect width="20" height="20" fill="currentColor"/></g>"##.to_string(),
            vec![],
        ),
    ] {
        let (elements, pixels) = unread(&fonts, &body);
        assert_eq!(elements, warnings, "{body}");
        assert!(pixels == green, "{body}");
    }
    let (elements, _) = unread(
        &fonts,
        r#"<rect width="20" height="20" fill="color(xyz 0 1 0)"/>"#,
    );
    assert_eq!(elements, ["svg[fill]"]);
}

#[test]
fn the_color_behind_the_outer_svg_fills_its_image_as_in_chromium() {
    let fonts = Fonts::new();
    let inner = r#"<svg x="9" width="9" height="9" style="background:red"/>"#;
    let nested = "<image width=\"60\" height=\"40\" href=\"data:image/svg+xml,\
        %3Csvg xmlns='http://www.w3.org/2000/svg' width='6' height='4' style='background:red'/%3E\"/>";
    for (attrs, body, color) in [
        (r#"style="background:#0d1117""#, "", [13, 17, 23]),
        (
            r#"style="background-color:rgba(255,0,0,.5)" viewBox="0 0 9 1""#,
            "",
            [255, 127, 127],
        ),
        (r#"style="background:#08c" opacity=".5""#, "", [0, 136, 204]),
        (
            r#"style="background:#08c" visibility="hidden""#,
            "",
            [0, 136, 204],
        ),
        (
            r#"style="background-color:red;background:#08c""#,
            "",
            [0, 136, 204],
        ),
        (
            r#"style="background:#08c;background-color:red""#,
            "",
            [255, 0, 0],
        ),
        (r#"style="background:#08c;background:none""#, "", [255; 3]),
        (
            r#"style="background:#08c;background-color:none""#,
            "",
            [0, 136, 204],
        ),
        (
            r#"style="color:#0a0;background:currentColor""#,
            "",
            [0, 170, 0],
        ),
        ("", "<style>svg{background:#08c}</style>", [0, 136, 204]),
        ("", inner, [255; 3]),
        ("", nested, [255, 0, 0]),
        (r#"background="red" background-color="red""#, "", [255; 3]),
    ] {
        let svg = format!(r#"<svg width="60" height="40" {attrs}>{body}</svg>"#);
        let (_, _, pixels) = image(&fonts, svg.as_bytes()).unwrap();
        for pixel in pixels.as_chunks::<4>().0 {
            let near = |k: usize| pixel[k].abs_diff(color[k]) <= 1;
            assert!((0..3).all(near), "{svg}: {pixel:?}");
        }
    }
}

#[test]
fn an_svg_with_an_empty_view_box_draws_nothing_as_in_chromium() {
    let fonts = Fonts::new();
    let red = r#"<path d="M0 0h9v9H0z" fill="red"/>"#;
    let size = r#"width="30" height="20""#;
    for (view, drawn) in [
        ("0 0 9 9", true),
        ("0 0 0 9", false),
        ("0 0 9 0", false),
        ("0 0 -0 9", false),
        ("0 0 1e-60 9", false),
        ("0 0 9e-7 9", false),
        ("0 0 1e-6 1e-6", true),
        ("0 0 -9 9", true),
        ("0 0 0 9 9", true),
    ] {
        let own = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" {size} viewBox="{view}">{red}</svg>"#
        );
        let data = BASE64.encode(&own);
        for (outer, body) in [
            (format!(r#"viewBox="{view}""#), red.to_string()),
            (String::new(), own),
            (
                String::new(),
                format!(r#"<image {size} href="data:image/svg+xml;base64,{data}"/>"#),
            ),
            (
                String::new(),
                format!(
                    r##"<pattern id="p" {size} patternUnits="userSpaceOnUse" viewBox="{view}">{red}</pattern><path d="M0 0h30v20H0z" fill="url(#p) lime"/>"##
                ),
            ),
        ] {
            let svg = format!(r#"<svg {size} style="background:lime" {outer}>{body}</svg>"#);
            let (_, _, pixels) = image(&fonts, svg.as_bytes()).unwrap();
            let pixels = pixels.as_chunks::<4>().0;
            let found = pixels.contains(&[255, 0, 0, 255]);
            let blank = pixels.iter().all(|p| *p == [0, 255, 0, 255]);
            assert_eq!((found, blank), (drawn, !drawn), "{svg}");
        }
    }
}

#[test]
fn an_svg_image_with_a_side_under_half_a_unit_is_empty_as_in_chromium() {
    let fonts = Fonts::new();
    let red = r#"<path d="M-999-999h1999v1999h-1999z" fill="red"/>"#;
    let (large, meet, none) = (
        r#"width="100" height="80""#,
        "",
        r#"preserveAspectRatio="none""#,
    );
    for (width, height, fit, own, drawn) in [
        (0.6, 0.6, meet, large, true),
        (0.5, 0.9, meet, large, true),
        (0.49999, 0.9, meet, large, false),
        (0.9, 0.4999, meet, large, false),
        (0.9, 0.9, meet, r#"width=".4" height=".4""#, true),
        (0.9, 0.9, none, r#"width=".5" height=".5""#, true),
        (0.9, 0.9, none, r#"width=".4" height="80""#, false),
        (0.9, 0.9, none, r#"width=".6" height=".4""#, false),
        (0.9, 0.9, none, r#"width="0" height="40""#, false),
        (0.9, 0.9, none, r#"width=".4""#, false),
        (0.9, 0.9, none, r#"viewBox="0 0 4 900""#, false),
        (0.9, 0.9, none, r#"viewBox="0 0 .4 .4""#, true),
        (0.4, 0.4, none, large, true),
        (
            0.9,
            0.9,
            none,
            r#"width=".4" preserveAspectRatio="none""#,
            true,
        ),
        (
            0.9,
            0.4,
            none,
            r#"height="1.6" preserveAspectRatio="none""#,
            false,
        ),
    ] {
        let data = BASE64.encode(format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" {own}>{red}</svg>"#
        ));
        let svg = format!(
            r#"<svg width="100" height="100"><g transform="scale(100)"><image width="{width}" height="{height}" {fit} href="data:image/svg+xml;base64,{data}"/></g></svg>"#
        );
        let (_, _, pixels) = image(&fonts, svg.as_bytes()).unwrap();
        let found = pixels.as_chunks::<4>().0.contains(&[255, 0, 0, 255]);
        assert_eq!(found, drawn, "{width} x {height} {fit} {own}");
    }
}

#[test]
fn long_styles_on_many_elements_take_no_longer_to_check() {
    let fonts = Fonts::new();
    let long = "a ".repeat(500_000);
    let many = "<g class=\"a\"/>".repeat(90_000);
    let deep = "@media a{".repeat(100_000);
    for css in [
        format!(".a{{font-family:{long};letter-spacing:{long}}}"),
        format!("{deep}.a{{fill:red}}{}", "}".repeat(100_000)),
    ] {
        let svg = format!(r#"<svg width="9" height="9"><style>{css}</style>{many}</svg>"#);
        let start = ThreadTime::now();
        render(&fonts, svg.as_bytes());
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }
}

#[test]
fn only_one_line_of_plain_text_in_a_foreign_object_is_drawn() {
    let fonts = all_fonts();
    let shown = |body: &str| {
        let svg = format!(r#"<svg width="200" height="60">{body}</svg>"#);
        let (_, _, pixels) = image(&fonts, svg.as_bytes()).unwrap();
        let warnings = render(&fonts, svg.as_bytes()).report.warnings;
        let elements = warnings.into_iter().map(|w| w.element);
        let of_svg: Vec<String> = elements.filter(|e| e.starts_with("svg")).collect();
        (of_svg, pixels)
    };
    let foreign = |style: &str, inner: &str| {
        let inner = inner.replace("<div", r#"<div xmlns="http://www.w3.org/1999/xhtml""#);
        shown(&format!(
            r#"<foreignObject x="10" y="8" width="150" height="30" style="font-size:14px;line-height:1.5;color:red;{style}">{inner}</foreignObject>"#
        ))
    };
    let word = "<div>word</div>";
    let (warnings, left) = foreign("", word);
    assert_eq!(warnings, [""; 0]);
    let text = r#"<text x="10" y="24" fill="red" font-size="14">word</text>"#;
    assert!(left == shown(text).1);
    assert!(left == foreign("text-align:left", word).1);
    assert!(left != foreign("text-align:center", word).1);
    assert!(left != foreign("text-align:right", word).1);
    let empty = shown("").1;
    for (style, inner) in [
        ("", "<div>more words than one line of this size has</div>"),
        ("", "<div>two</div><div>blocks</div>"),
        ("", "<div>one <b>bold</b> word</div>"),
        ("", r#"<div style="color:blue">word</div>"#),
        ("", "<p>word</p>"),
        ("", "word"),
        ("padding:4px", word),
        ("line-height:3", word),
        ("text-align:justify", word),
        ("", "<style>div{padding:4px}</style><div>word</div>"),
    ] {
        let (warnings, pixels) = foreign(style, inner);
        assert_eq!(warnings, ["svg[foreignObject]"], "{style} {inner}");
        assert!(pixels == empty, "{style} {inner}");
    }
    let inside = |div: &str| {
        format!(r#"<foreignObject width="150" height="30">{div}word</div></foreignObject>"#)
    };
    let known = inside(r#"<div xmlns="http://www.w3.org/1999/xhtml">"#);
    let other = inside(r#"<div xmlns="other">"#);
    let none = inside("<div>");
    assert_eq!(shown(&known).0, [""; 0]);
    for body in [
        format!("<style>div{{padding:4px}}</style>{known}"),
        other,
        none,
    ] {
        assert_eq!(
            shown(&body),
            (vec!["svg[foreignObject]".to_string()], empty.clone())
        );
    }
}

#[test]
fn a_box_style_of_the_outer_svg_adds_a_warning_and_none_of_an_inner_one() {
    let fonts = Fonts::new();
    let warnings = |svg: &str| -> Vec<String> {
        let found = render(&fonts, svg.as_bytes()).report.warnings;
        let found = found.into_iter().map(|w| w.element);
        found.filter(|e| e.starts_with("svg")).collect()
    };
    for (style, element) in [
        ("background: linear-gradient(red, blue)", "svg[background]"),
        (
            "background-color: color(xyz 0 1 0)",
            "svg[background-color]",
        ),
        ("background: var(--x, url(a.png))", "svg[background]"),
        ("border-top-left-radius: 9px", "svg[border-radius]"),
        ("border-left: 2px solid", "svg[border]"),
        ("padding-left: 9px", "svg[padding]"),
        ("margin: 9px", "svg[margin]"),
    ] {
        let outer = format!(r#"<svg width="20" height="20" style="{style}"><g/></svg>"#);
        let inner = format!(r#"<svg width="20" height="20">{outer}</svg>"#);
        assert_eq!(warnings(&outer), [element]);
        assert_eq!(warnings(&inner), [""; 0], "{style}");
    }
    let cut = r#"<svg width="20" height="20" style="clip-path: inset(5px)"><g/></svg>"#;
    assert_eq!(warnings(cut), ["svg[clip-path]"]);
    let idle = r#"<svg width="100%" viewBox="0 0 9 9" style="width:100%;height:auto;overflow:visible;background:none;margin:0 auto;border-color:red"><g/></svg>"#;
    assert_eq!(warnings(idle), [""; 0]);
}

#[test]
fn a_zoom_of_the_outer_svg_adds_a_warning_when_the_image_has_no_ratio() {
    let fonts = Fonts::new();
    for (size, zoom, expected) in [
        (r#"width="64" height="40""#, "8", false),
        (r#"width="4em" height="2.5em""#, "8", false),
        (r#"viewBox="0 0 64 40""#, "8", false),
        (r#"width="100%" viewBox="0 0 64 40""#, "8", false),
        (r#"width="64""#, "8", true),
        (r#"width="100%" height="100%""#, "50%", true),
        (r#"width="100%" height="100%""#, "100%", false),
        (r#"width="zz" height="40""#, "8", true),
    ] {
        let svg = format!(r#"<svg {size} style="zoom: {zoom}"><rect width="9" height="9"/></svg>"#);
        let found = render(&fonts, svg.as_bytes()).report.warnings;
        let warns = found.iter().any(|w| w.element == "svg[zoom]");
        assert_eq!(warns, expected, "{size} {zoom}");
    }
}

#[test]
fn a_part_of_an_svg_that_sosie_leaves_out_adds_a_warning() {
    let fonts = all_fonts();
    let rect = r#"<rect width="20" height="20"/>"#;
    let word = r#"<text y="15">word</text>"#;
    for (body, warnings) in [
        (r#"<foreignObject width="20" height="20"><div>word</div></foreignObject>"#.to_string(), vec!["svg[foreignObject]"]),
        (r#"<switch><foreignObject width="20" height="20"><div>word</div></foreignObject><text y="9">word</text></switch>"#.to_string(), vec!["svg[foreignObject]"]),
        (format!(r##"<pattern id="p" width="1" height="1">{rect}</pattern><rect width="20" height="20" fill="url(#p)"/>"##), vec![]),
        (format!(r##"<symbol id="s">{rect}</symbol><use href="#s"/>"##), vec!["svg[symbol]"]),
        (format!(r##"<marker id="m">{rect}</marker><path d="M0 0H9" marker-end="url(#m)"/>"##), vec![]),
        (format!(r##"<linearGradient id="g"/><marker id="m" fill="context-stroke">{rect}</marker><path d="M0 0H9" stroke="url(#g)" marker-end="url(#m)"/>"##), vec!["svg[context-stroke]"]),
        (r##"<filter id="f"><feTile/></filter><rect width="9" height="9" filter="url(#f)"/>"##.to_string(), vec!["svg[filter]"]),
        (r#"<rect width="9" height="9" style="filter: blur(2px)"/>"#.to_string(), vec!["svg[filter]"]),
        (r#"<rect width="9" height="9" style="clip-path: circle(4px)"/>"#.to_string(), vec![]),
        (r#"<rect width="9" height="9" style="clip-path: inset(calc(1px + 1%) round 2px)"/>"#.to_string(), vec![]),
        (r#"<rect width="9" height="9" style="clip-path: xywh(0 0 5px 5px)"/>"#.to_string(), vec!["svg[clip-path]"]),
        (r#"<rect width="9" height="9" style="clip-path: circle(4px) view-box"/>"#.to_string(), vec!["svg[clip-path]"]),
        (r#"<rect width="9" height="9" style="clip-path: inset(1vw)"/>"#.to_string(), vec!["svg[clip-path]"]),
        (r#"<clipPath id="c"><rect width="9" height="9" style="clip-path: circle(4px)"/></clipPath><rect width="9" height="9" clip-path="url(#c)"/>"#.to_string(), vec!["svg[clip-path]"]),
        (r#"<clipPath id="c" style="clip-path: circle(4px)"><rect width="9" height="9"/></clipPath><rect width="9" height="9" clip-path="url(#c)"/>"#.to_string(), vec!["svg[clip-path]"]),
        (r##"<rect id="r" width="9" height="9" style="clip-path: circle(4px)"/><clipPath id="c"><use href="#r"/></clipPath><path d="M0 0h9v9z" clip-path="url(#c)"/>"##.to_string(), vec!["svg[clip-path]"]),
        (format!(r##"<defs><g id="a" style="fill:light-dark(red,blue)">{rect}</g></defs><g style="color-scheme:dark"><use href="#a"/></g>"##), vec!["svg[color-scheme]"]),
        (format!(r##"<defs><g id="a" style="fill:light-dark(red,blue)">{rect}</g></defs><g style="color-scheme:light"><g style="color-scheme:normal"><use href="#a"/></g></g>"##), vec![]),
        (r#"<rect width="9" height="9" style="fill:light-dark(red,Canvas)"/>"#.to_string(), vec![]),
        (r#"<rect width="9" height="9" style="color-scheme:dark;fill:light-dark(red,Canvas)"/>"#.to_string(), vec!["svg[fill]"]),
        (r#"<image width="20" height="20" href="data:image/png;base64,AAAA"/>"#.to_string(), vec!["svg[image]"]),
        (r#"<image width="20" height="20" href="a.png"/>"#.to_string(), vec![]),
        (r#"<text y="15" word-spacing="2">word</text>"#.to_string(), vec!["svg[word-spacing]"]),
        (format!(r#"<g style="letter-spacing: round(1.4px, 1px)">{word}</g>"#), vec!["svg[letter-spacing]"]),
        (format!(r#"<style>text{{font: italic 9px serif}}</style>{word}"#), vec![]),
        (format!(r#"<style>text{{font: caption}}</style>{word}"#), vec!["svg[font]"]),
        (format!(r#"<style>text{{font: small-caps 1rem serif}}</style>{word}"#), vec!["svg[font-variant]"]),
        ("<text y=\"15\">\u{1f600}</text>".to_string(), vec![]),
        ("<text y=\"15\" font-size=\"5000\">\u{1f600}</text>".to_string(), vec!["svg[emoji]"]),
        ("<text y=\"15\" font-size=\"5000\" fill=\"none\">\u{1f600}</text>".to_string(), vec![]),
        ("<text y=\"15\" font-size=\"5000\" fill=\"#0000\">\u{1f600}</text>".to_string(), vec![]),
        (format!("<style>g rect{{fill:red}}</style><g>{rect}</g>"), vec![]),
        (format!("<style>rect:nth-child(2){{fill:red}}</style>{rect}"), vec!["svg[selector]"]),
        (format!("<style>rect,:nope{{fill:red}}</style>{rect}"), vec!["svg[selector]"]),
        (format!("<style>rect,::nope{{fill:red}}</style>{rect}"), vec!["svg[selector]"]),
        (format!("<style>rect,::selection{{fill:red}}</style>{rect}"), vec![]),
        (format!("<style>g{{rect:nth-child(2){{fill:red}}}}</style><g>{rect}</g>"), vec!["svg[selector]"]),
        (format!("<style>g:nth-child(2){{rect{{fill:red}}}}</style><g>{rect}</g>"), vec!["svg[selector]"]),
        (format!("<style>rect{{@media (min-width: 9px){{fill:red}}}}</style>{rect}"), vec!["svg[@media]"]),
        (format!("<style>@media (min-width: 9px){{rect{{fill:red}}}}</style>{rect}"), vec!["svg[@media]"]),
        (format!("<style>@media (prefers-color-scheme: dark){{rect{{fill:red}}}}</style>{rect}"), vec![]),
        (format!("<style>@supports (fill: red){{rect{{fill:red}}}}</style>{rect}"), vec![]),
        (format!("<style>@supports (display: grid){{rect{{fill:red}}}}</style>{rect}"), vec!["svg[@supports]"]),
        (format!("<style>@supports selector(a > b){{rect{{fill:red}}}}</style>{rect}"), vec!["svg[@supports]"]),
        (format!("<style>@supports not selector(a > b){{rect{{fill:red}}}}</style>{rect}"), vec!["svg[@supports]"]),
        (format!("<style>@supports (fill: red) and selector(a > b){{rect{{fill:red}}}}</style>{rect}"), vec!["svg[@supports]"]),
        (format!("<style>@supports (display: grid) or (fill: red){{rect{{fill:red}}}}</style>{rect}"), vec![]),
        (format!("<style>@supports not ((fill red) or (nonsense:)){{rect{{fill:red}}}}</style>{rect}"), vec![]),
        (format!("<style>@supports (opacity: round(.5, .1)){{rect{{fill:red}}}}</style>{rect}"), vec!["svg[@supports]"]),
        (r#"<rect width="9" height="9" stroke="red" style="stroke-width:env(a, 3px)"/>"#.to_string(), vec!["svg[stroke-width]"]),
        (format!("<style>@supports (display: grid) and (fill: 3){{rect{{fill:red}}}}</style>{rect}"), vec![]),
        (format!(r#"<style>@font-face{{font-family:"Hand";src:url(data:font/woff2;base64,AAAA)}}</style><g font-family="hand, serif">{word}</g>"#), vec!["svg[@font-face]"]),
        (format!(r##"<defs><foreignObject><div>word</div></foreignObject></defs><pattern id="p">{rect}</pattern><symbol>{rect}</symbol>{rect}"##), vec![]),
        (format!(r#"<g word-spacing="2">{rect}</g>"#), vec![]),
        (r#"<text y="15" word-spacing="normal/**/">word</text>"#.to_string(), vec![]),
        (r#"<text y="15" letter-spacing="0em" font-variant="normal">word</text>"#.to_string(), vec![]),
        (r##"<rect width="9" height="9" filter="url(#none)" clip-path="none"/>"##.to_string(), vec![]),
        (format!("<style>g:hover rect{{fill:red}} .a .b{{fill:red}} g rect{{cursor:pointer}}</style><g>{rect}</g>"), vec![]),
        (format!("<style>@media print{{rect{{fill:red}}}} @media (prefers-reduced-motion: reduce){{rect{{fill:red}}}}</style>{rect}"), vec![]),
        (format!(r#"<style>@font-face{{font-family:Hand;src:url(https://example.com/a.woff2)}}</style><g font-family="Hand">{word}</g>"#), vec![]),
        (r#"<image width="20" height="20" href="https://example.com/a.png"/>"#.to_string(), vec![]),
        (r#"<g opacity="0"><rect width="9" height="9"/><animate attributeName="opacity" from="0" to="1" dur="1s"/></g>"#.to_string(), vec!["svg[animation]"]),
        (format!("<style>@keyframes in{{to{{opacity:1}}}} rect{{opacity:0;animation:in 1s forwards}}</style>{rect}"), vec![]),
        (format!("<style>@keyframes in{{to{{visibility:visible}}}} rect{{animation:in 1s forwards}}</style>{rect}"), vec!["svg[animation]"]),
        (format!("<style>@keyframes in{{to{{opacity:1}}}} rect{{opacity:0;animation:in calc(1s) forwards}}</style>{rect}"), vec!["svg[animation]"]),
        (r#"<rect width="9" height="9" style="transform:rotate3d(0,0,1,9deg)"/>"#.to_string(), vec!["svg[transform]"]),
        (r#"<rect width="9" height="9" style="transform:rotate(9deg);transform-box:stroke-box"/>"#.to_string(), vec!["svg[transform-box]"]),
        (r#"<rect width="9" height="9" style="offset-path:circle(5px)"/>"#.to_string(), vec!["svg[offset-path]"]),
        (r#"<rect width="9" height="9" style="offset-path:path('M0 0H9');offset-distance:round(9px,2px)"/>"#.to_string(), vec!["svg[offset-distance]"]),
        (r#"<rect width="9" height="9" style="offset-path:path('M0 0H9');offset-distance:calc(1px);offset-rotate:calc(9deg)"/>"#.to_string(), vec!["svg[offset-rotate]"]),
        (r#"<rect width="9" height="9" style="offset-distance:round(9px,2px);offset-rotate:calc(9deg)"/>"#.to_string(), vec![]),
        (r#"<rect width="9" height="9" style="offset-path:path('M0 0H9');offset-anchor:left 1px top 2px"/>"#.to_string(), vec!["svg[offset-anchor]"]),
        (r##"<linearGradient id="g" style="transform:rotate(9deg)"><stop/></linearGradient><rect width="9" height="9" fill="url(#g)"/>"##.to_string(), vec!["svg[transform]"]),
        (r#"<path d="M0 9H20" stroke="red" pathLength="1" stroke-dasharray=".5"/>"#.to_string(), vec![]),
        (r#"<g transform="scale(2)" style="transform-origin: round(9px, 2px) 50%"><rect width="9" height="9"/></g>"#.to_string(), vec!["svg[transform-origin]"]),
        (r##"<path id="p" d="M0 15H20"/><text><textPath href="#p">word</textPath></text>"##.to_string(), vec![]),
        (r##"<path id="p" d="M0 15H20"/><text><textPath href="#p" startOffset="round(9px,2px)">word</textPath></text>"##.to_string(), vec!["svg[startOffset]"]),
        (r##"<path id="p" d="M0 15H20"/><text><textPath href="#p" textLength="9">word</textPath></text>"##.to_string(), vec!["svg[textLength]"]),
        (r##"<path id="p" d="M0 15H20"/><text textLength="9" lengthAdjust="spacingAndGlyphs"><textPath href="#p">word</textPath></text>"##.to_string(), vec!["svg[lengthAdjust]"]),
        (r##"<path id="p" d="M0 15H20"/><text><textPath href="#p" xml:space="preserve">a  b</textPath></text>"##.to_string(), vec![]),
        (r#"<rect width="9" height="9" style="fill-opacity: round(.5, .1)"/>"#.to_string(), vec!["svg[fill-opacity]"]),
        (r#"<rect width="mod(9px,5px)" height="9"/>"#.to_string(), vec!["svg[width]"]),
        (r#"<rect y="NaN" width="9" height="NaN" rx="round" stroke-width="pi"/>"#.to_string(), vec![]),
        (r#"<rect width="9" height="calc(NaN * 1px)"/>"#.to_string(), vec!["svg[height]"]),
        (r#"<text y="15" style="font-variant-numeric: lining-nums Tabular-nums">12</text>"#.to_string(), vec![]),
        (r#"<text y="15" font-variant="tabular-nums">12</text>"#.to_string(), vec![]),
        (r#"<text y="15" style="font-variant-numeric: tabular-nums oldstyle-nums">12</text>"#.to_string(), vec!["svg[font-variant-numeric]"]),
        (format!(r#"<rect width="min({}9px)" height="9"/>"#, "9px,".repeat(300)), vec!["svg[width]"]),
        (r#"<path d="M0 9h9" stroke="red" stroke-dasharray="1px hypot(3px,4px)"/>"#.to_string(), vec!["svg[stroke-dasharray]"]),
        (r#"<path d="M0 9h9" stroke="red" style="stroke-dashoffset:rem(9px,5px)"/>"#.to_string(), vec!["svg[stroke-dashoffset]"]),
        (r#"<rect style="width:calc(9px * sign(1px))" height="9"/>"#.to_string(), vec!["svg[width]"]),
        (r##"<g font-size="9"><g id="u"><rect width="1ch" height="9"/></g></g><use href="#u"/>"##.to_string(), vec!["svg[width]"]),
        (r##"<g id="u"><rect width="1ch" height="9"/></g><use href="#u" x="1lh"/><g font-size="9"><use href="#p"/></g><path id="p" d="M0 0h9"/>"##.to_string(), vec![]),
        (r#"<circle r="4" style="cx:env(none, 9px)"/>"#.to_string(), vec!["svg[cx]"]),
        (r#"<g style="width:round(9px,2px);x:round(9px,2px)"><circle r="4" style="height:round(9px,2px)"/></g>"#.to_string(), vec![]),
        (r#"<image width="20" href="data:image/png;base64,AAAA"/>"#.to_string(), vec!["svg[image]"]),
        (r#"<image width="calc(9px)" href="data:image/png;base64,AAAA"/>"#.to_string(), vec!["svg[image]"]),
        (format!("<style>@media (prefers-color-scheme: dark){{rect{{--a:red}}}}</style>{rect}"), vec![]),
        (r#"<rect width="9" height="9" style="rotate:20deg"/>"#.to_string(), vec!["svg[rotate]"]),
        (r#"<text y="15" rotate="0 20">word</text>"#.to_string(), vec!["svg[rotate]"]),
        (r#"<text y="15" xml:space="preserve">two  words</text>"#.to_string(), vec![]),
        (r#"<text y="15" style="white-space:pre">two  words</text>"#.to_string(), vec![]),
        (r#"<text y="15" style="white-space:preserve nowrap">two  words</text>"#.to_string(), vec!["svg[white-space]"]),
        (r#"<svg width="9" height="9" overflow="visible"><rect width="20" height="20"/></svg>"#.to_string(), vec![]),
        (r#"<text y="15" systemLanguage="de">Wort</text>"#.to_string(), vec!["svg[systemLanguage]"]),
        (r#"<g style="overflow:visible;margin:0 auto;mix-blend-mode:passthrough"><text y="15" xml:space="preserve" style="white-space:pre;letter-spacing:0px">two words</text></g>"#.to_string(), vec![]),
        (format!(r##"<filter id="f"><feColorMatrix values="1 0 0 0 0 0 1 0 0 0 0 0 1 0 0 0 0 0 1 0"/></filter><g filter="url(#f)">{rect}</g>"##), vec![]),
        (format!("<style>@keyframes in{{from{{opacity:0}}}} rect{{animation:in 1s}}</style>{rect}"), vec![]),
        (r#"<rect width="9" height="9" opacity="0" pathLength="1" style="transform-origin:center"/>"#.to_string(), vec![]),
    ] {
        assert_eq!(unread(&fonts, &body).0, warnings, "{body}");
    }
}

#[test]
fn svg_text_draws_shared_marks_and_emoji_with_the_pack_it_requests() {
    for (text, packs) in [
        ("தமிழ்<tspan>।</tspan>", &[Pack::Tamil][..]),
        (
            "தமிழ்<tspan x='150'>।</tspan>",
            &[Pack::Bengali, Pack::Tamil],
        ),
        ("🚀", &[Pack::Emoji]),
    ] {
        let svg =
            format!("<svg width='200' height='70'><text y='48' font-size='44'>{text}</text></svg>");
        let svg = svg.as_bytes();
        let preflight = Fonts::preflight();
        let fallback = image(&preflight, svg).unwrap();
        assert_eq!(preflight.wanted(), packs);
        let drawn = image(&with_packs(packs), svg).unwrap();
        assert!(drawn != fallback, "{text}");
        assert!(drawn == image(&all_fonts(), svg).unwrap(), "{text}");
    }
}

#[test]
fn italic_svg_text_requests_the_faces_it_draws_with() {
    for (families, text, packs) in [
        ("sans-serif", "thin", &[Pack::SansItalic][..]),
        (
            "sans-serif",
            "thin <tspan font-weight='700'>fat</tspan>",
            &Pack::SANS_ITALIC,
        ),
        (
            "monospace, sans-serif",
            "‽",
            &[Pack::SansItalic, Pack::MonoItalic],
        ),
        ("monospace", "thin", &[Pack::MonoItalic]),
        (
            "monospace",
            "<tspan font-weight='700'>fat</tspan>",
            &[Pack::MonoBoldItalic],
        ),
    ] {
        let svg = format!(
            "<svg width='90' height='24'><text x='2' y='16' font-family='{families}' font-style='italic'>{text}</text></svg>"
        );
        let svg = svg.as_bytes();
        let preflight = Fonts::preflight();
        let without = image(&preflight, svg).unwrap();
        assert_eq!(preflight.wanted(), packs, "{families}: {text}");
        let drawn = image(&with_packs(packs), svg).unwrap();
        assert!(drawn != without, "{families}: {text}");
        assert!(
            drawn == image(&all_fonts(), svg).unwrap(),
            "{families}: {text}"
        );
    }
}

#[test]
fn svg_text_requests_the_pack_of_the_cjk_font_it_names() {
    for (families, weight, packs) in [
        ("Noto Sans CJK SC, Noto Sans", 400, &[Pack::Cjk][..]),
        ("Noto Sans Mono CJK KR, Noto Sans", 700, &[Pack::Cjk]),
        ("Noto Sans CJK JP", 700, &[Pack::Cjk]),
        ("Noto Sans, Noto Sans CJK SC", 400, &[]),
        ("Noto Sans SC, Noto Sans", 400, &[]),
    ] {
        let svg = format!(
            "<svg width='90' height='24'><text y='16' font-family='{families}' font-weight='{weight}'>page so</text></svg>"
        );
        let svg = svg.as_bytes();
        let preflight = Fonts::preflight();
        image(&preflight, svg).unwrap();
        assert_eq!(preflight.wanted(), packs, "{families}");
        let drawn = image(&with_packs(packs), svg).unwrap();
        assert!(drawn == image(&all_fonts(), svg).unwrap(), "{families}");
    }
}

#[test]
fn svg_fallback_keeps_the_accent_with_its_base() {
    let fonts = all_fonts();
    let draw = |family: &str| {
        let svg = format!(
            "<svg width='80' height='48'><text y='36' font-size='32' font-family='{family}'>ა\u{301}</text></svg>"
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    assert!(draw("sans-serif") == draw("Noto Sans Georgian"));
}

#[test]
fn a_png_that_ends_too_early_has_no_icon() {
    let fonts = all_fonts();
    let cut = "iVBORw0KGgoAAAANSUhEUgAAABQAAAAKCAIAAAA7N+mxAAAAF0lEQVR4nGPkzLzFQC5gIlvnqOYRoxkALhIBYGtgGIkAAAAASUU=";
    let draw = |href: &str| {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><image width="40" height="40" href="{href}"/></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    let empty = draw("");
    assert!(draw(&format!("data:image/png;base64,{cut}")) == empty);
    assert!(draw("data:image/png;base64,iVBORw0KGgo=") != empty);
}

#[test]
fn an_svg_draws_nothing_from_outside_its_bytes() {
    let fonts = all_fonts();
    let plain = br##"<svg xmlns="http://www.w3.org/2000/svg" width="60" height="20"><rect width="60" height="20" fill="#4c1"/><image href="data:," width="60" height="20"/><image href="data:," width="60" height="20"/><text x="4" y="14" fill="#fff" font-size="11">ok</text></svg>"##;
    let reaching = br##"<?xml version="1.0"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="60" height="20">
<style>@import url(https://example.com/a.css); rect { fill: url(https://example.com/p.svg#g) #4c1 }</style>
<script>document.body.innerHTML = "x"</script>
<rect width="60" height="20" fill="#4c1"/>
<image href="https://example.com/a.png" width="60" height="20"/>
<image xlink:href="file:///etc/passwd" width="60" height="20"/>
<use href="https://example.com/s.svg#shape"/>
<foreignObject width="60" height="20"><p>html</p></foreignObject>
<text x="4" y="14" fill="#fff" font-size="11">ok</text></svg>"##;
    let a = image(&fonts, plain).expect("plain draws");
    let b = image(&fonts, reaching).expect("the reaching SVG draws");
    assert!(a == b, "external references changed the image");
}

fn fanned(size: u32, leaf: &str, levels: usize) -> String {
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{size}\" height=\"{size}\"><defs>{leaf}"
    );
    for level in 1..=levels {
        svg.push_str(&format!("<g id=\"a{level}\">"));
        for _ in 0..10 {
            svg.push_str(&format!("<use href=\"#a{}\"/>", level - 1));
        }
        svg.push_str("</g>");
    }
    svg.push_str(&format!("</defs><use href=\"#a{levels}\"/></svg>"));
    svg
}

#[test]
fn a_stroked_curve_in_map_coordinates_draws() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="500000 5500000 20 20"><path fill="none" stroke="red" stroke-width="4" d="M500000 5500010c5-8 15 8 20 0"/></svg>"##;
    let (_, _, px) = image(&all_fonts(), svg.as_bytes()).unwrap();
    assert!(px.chunks(4).any(|p| p == [255, 0, 0, 255]));
}

#[test]
fn an_svg_past_its_budget_draws_as_absent() {
    let fonts = all_fonts();
    let named = |n: usize| {
        let names: String = (0..n).map(|i| format!(" a{i}=''")).collect();
        format!("<svg xmlns='http://www.w3.org/2000/svg' width=\"20\" height=\"20\"{names}/>")
    };
    let attributes = named(17_000);
    let inner = BASE64.encode(named(8_000));
    let attributes_again = format!(
        "<svg width=\"20\" height=\"20\"><image id=\"a\" width=\"20\" height=\"20\" href=\"data:image/svg+xml;base64,{inner}\"/>{}</svg>",
        "<use href=\"#a\"/>".repeat(100)
    );
    let parts = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"><g opacity=\".5\"><path fill=\"none\" stroke=\"red\" stroke-width=\"100\" transform=\"translate(9e6) scale(1e3)\" d=\"{}\"/></g></svg>",
        "M0 0C6.2220783 4.5069304 0 0 6.222076 4.5069366".repeat(40)
    );
    let visits = fanned(20, "<g id=\"a0\"/>", 7);
    let zigzag = "L1 1L2 0".repeat(2_500);
    let heavy = fanned(20, &format!("<path id=\"a0\" d=\"M0 0{zigzag}\"/>"), 3);
    let viewports = fanned(800, "<svg id=\"a0\" width=\"800\" height=\"800\"/>", 4);
    let lines: String = (0..2_000)
        .map(|i| format!("M{} 0V800", i as f32 * 0.4))
        .collect();
    let tall = fanned(800, &format!("<path id=\"a0\" d=\"{lines}\"/>"), 1);
    let deep = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\">{}<rect width=\"20\" height=\"20\"/>{}</svg>",
        "<g>".repeat(200),
        "</g>".repeat(200)
    );
    let cascade = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"><style>{}</style>{}</svg>",
        ".a{fill:red}".repeat(2_000),
        "<rect class=\"a\" width=\"1\" height=\"1\"/>".repeat(1_000)
    );
    let chain = format!(
        "<svg width=\"20\" height=\"20\"><style>{}rect{{fill:red}}</style>{}</svg>",
        "*~".repeat(2_000),
        "<rect width=\"1\" height=\"1\"/>".repeat(1_000)
    );
    let gradients = format!(
        "<svg width=\"20\" height=\"20\"><linearGradient id=\"g\"><stop stop-color=\"lab(50 9 9)\"/>{}</linearGradient>{}</svg>",
        "<stop/>".repeat(100),
        "<rect width=\"1\" height=\"1\" fill=\"url(#g)\"/>".repeat(100)
    );
    let styled = format!(
        "<svg width=\"20\" height=\"20\"><style>.s{{stop-color:rgb(1 2{}3)}}</style><linearGradient id=\"g\">{}</linearGradient>{}</svg>",
        " ".repeat(10_000),
        "<stop class=\"s\"/>".repeat(100),
        "<rect width=\"1\" height=\"1\" fill=\"url(#g)\"/>".repeat(100)
    );
    let dashed = |shape: &str, count: usize| {
        let shapes = format!("<{shape} pathLength=\"9\"/>").repeat(count);
        format!(
            "<svg width=\"20\" height=\"20\"><g stroke=\"red\" stroke-dasharray=\"5\" visibility=\"hidden\">{shapes}</g></svg>"
        )
    };
    let far = 2f32.powi(114);
    let cubic = format!("path d=\"M0 0C{far} 0 {far} {far} 0 {far}\"");
    let quad = format!("path d=\"M0 0Q{far} 0 {far} {far}\"");
    let circle = "circle r=\"1e9\"";
    let many = format!(
        "<svg width=\"20\" height=\"20\" stroke=\"red\" stroke-dasharray=\"1e6\">{}</svg>",
        "<path d=\"M0 10H4e10\"/>".repeat(20)
    );
    let emoji = |size: u32, text: &str, count: usize| {
        let text = format!("<text font-size=\"{size}\">{text}</text>").repeat(count);
        format!("<svg width=\"20\" height=\"20\">{text}</svg>")
    };
    for (name, svg) in [
        ("small emoji", emoji(1, &"🚀".repeat(17_000), 1)),
        ("large emoji", emoji(500, "🚀", 40)),
        ("long cubics", dashed(&cubic, 5_000)),
        ("long quads", dashed(&quad, 5_000)),
        ("long circles", dashed(circle, 1_500)),
        ("many dashes", many),
        ("visits", visits),
        ("heavy", heavy),
        ("viewports", viewports),
        ("tall", tall),
        ("deep", deep),
        ("cascade", cascade),
        ("chain", chain),
        ("gradients", gradients),
        ("styled stops", styled),
        ("attributes", attributes),
        ("attributes of an image in it", attributes_again),
        ("parts of stroked curves", parts),
    ] {
        let out = render(&fonts, svg.as_bytes());
        assert!(missing(&out), "{name}: {:?}", out.report.warnings);
    }
}

#[test]
fn the_svgs_of_one_body_share_one_budget() {
    let fonts = all_fonts();
    let zigzag = "L1 1L2 0".repeat(2_500);
    let svg = fanned(20, &format!("<path id=\"a0\" d=\"M0 0{zigzag}\"/>"), 2);
    let url = "https://camo.githubusercontent.com/heavy";
    let html: String = [20, 21, 22]
        .map(|w| format!("<p><img src=\"{url}\" alt=\"heavy\" width=\"{w}\"></p>"))
        .concat();
    let opts = Options {
        media: Media::new([(url.to_string(), Fetched::Loaded(svg_file(svg.as_bytes())))]),
        ..Options::new(800.0, Theme::Light)
    };
    let out = render_markdown(&fonts, &html, &opts).unwrap_or_else(|e| panic!("{e}"));
    let drawn = out
        .list
        .items
        .iter()
        .filter(|i| matches!(i, Item::Image { .. }))
        .count();
    assert_eq!(drawn, 2);
    assert!(missing(&out), "{:?}", out.report.warnings);
}

#[test]
fn a_hostile_svg_finishes() {
    let fonts = all_fonts();
    let masks: String = (0..60)
        .map(|i| {
            let (open, close) = ("<tspan>".repeat(120), "</tspan>".repeat(120));
            format!(r##"<mask id="m{i}" maskUnits="userSpaceOnUse" width="20" height="20"><text y="15">{open}<tspan mask="url(#m{})">a</tspan>{close}</text></mask>"##, i + 1)
        })
        .collect();
    let masks = format!(r##"{masks}<rect width="20" height="20" mask="url(#m0)"/>"##);
    let bodies = [
        masks.as_str(),
        r##"<mask id="m"><rect width="20" height="20" fill="#fff" mask="url(#m)"/></mask><rect width="20" height="20" mask="url(#m)"/>"##,
        r##"<clipPath id="c"><rect width="20" height="20"/></clipPath><g id="g" clip-path="url(#c)"><use href="#g"/><rect width="20" height="20"/></g>"##,
        r##"<filter id="f"><feGaussianBlur stdDeviation="3e17"/></filter><rect width="20" height="20" filter="url(#f)"/>"##,
        r##"<rect width="20" height="20" fill="#éé"/><rect width="20" height="20" stroke="#éa"/>"##,
        r##"<path d="M-1e30 10L1e30 10M10-1e30V1e30" stroke="#000" stroke-width=".5"/>"##,
    ];
    for body in bodies {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\">{body}</svg>"
        );
        let out = render(&fonts, svg.as_bytes());
        assert!(
            out.list
                .items
                .iter()
                .any(|i| matches!(i, Item::Image { .. }))
                || missing(&out),
            "{body}"
        );
    }
}

#[test]
fn lines_cost_more_when_they_cross() {
    let fonts = Fonts::new();
    let drawn = |lines: String| {
        let svg = format!(r#"<svg width="800" height="800"><path d="M0 0{lines}"/></svg>"#);
        !refused_soon(&fonts, &svg)
    };
    let mut seed = 7u32;
    let mut random = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) % 800
    };
    let crossing = (0..12_500).map(|_| format!("L{} {}", random(), random()));
    assert!(!drawn(crossing.collect()));
    let apart = (0..80_000).map(|i| format!("L{} {}", i % 2 * 9, i as f32 / 100.0));
    assert!(drawn(apart.collect()));
}

#[test]
fn an_image_without_a_side_has_the_size_of_chromium() {
    every_channel_is_within(2, "natural-images");
}

#[test]
fn an_image_at_its_own_size_keeps_its_pixels() {
    let fonts = Fonts::new();
    for (x, y, w, h) in [(1, 30, 29, 31), (0, 5, 26, 28), (52, 2, 27, 29)] {
        let picture = small_png(w, h);
        let svg = format!(
            r#"<svg width="90" height="70"><image x="{x}" y="{y}" width="{w}" height="{h}" href="data:image/png;base64,{picture}"/></svg>"#
        );
        let (wide, _, px) = shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).unwrap();
        let rows = px
            .chunks(wide as usize * 4)
            .skip(y as usize)
            .take(h as usize);
        let shown: Vec<u8> = rows
            .flat_map(|row| row.chunks(4).skip(x as usize).take(w as usize))
            .map(|p| p[0])
            .collect();
        assert!(shown == texels(w, h), "{x} {y}");
    }
}

#[test]
fn an_image_in_a_pattern_costs_twice_as_much() {
    let fonts = Fonts::new();
    let picture = small_png(9, 9);
    let drawn = |count: usize, tiled: bool| {
        let uses = r##"<use href="#i"/>"##.repeat(count);
        let images = format!(r#"<g clip-path="url(#c)">{uses}</g>"#);
        let body = if tiled {
            format!(
                r#"<pattern id="p" width="1" height="1">{images}</pattern><path d="M0 0H800V800H0" fill="url(#p)"/>"#
            )
        } else {
            images
        };
        let svg = format!(
            r#"<svg width="800" height="800"><defs><clipPath id="c"><path d="M0 0H9V9"/></clipPath><image id="i" width="800" height="800" preserveAspectRatio="none" href="data:image/png;base64,{picture}"/></defs>{body}</svg>"#
        );
        !refused_soon(&fonts, &svg)
    };
    assert!(drawn(80, false));
    assert!(drawn(40, true));
    assert!(!drawn(80, true));
}

#[test]
fn svg_text_is_bold_and_italic_in_a_family_that_sosie_does_not_have() {
    let fonts = all_fonts();
    let text = |family: &str, style: &str| {
        let svg = format!(
            r#"<svg width="200" height="30"><text y="20" {family} style="{style}">Repo 1,234</text></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    for style in [
        "font-weight:400",
        "font-weight:600",
        "font-weight:bold",
        "font-style:italic",
        "font-weight:700;font-style:italic",
    ] {
        let sans = text(r#"font-family="Noto Sans""#, style);
        for family in [
            "",
            r#"font-family="Arial""#,
            r#"font-family="'Segoe UI', Inter""#,
        ] {
            assert!(text(family, style) == sans, "{family} {style}");
        }
        let mono = text(r#"font-family="Liberation Mono""#, style);
        assert!(
            text(r#"font-family="Courier New""#, style) == mono,
            "{style}"
        );
    }
}

#[test]
fn text_without_a_size_in_pixels_is_as_large_as_in_chromium() {
    let fonts = all_fonts();
    let draw = |outer: &str, inner: &str| {
        let svg = format!(
            r#"<svg width="150" height="60"><g {outer}><text x="4" y="44" {inner}>Star</text></g></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    let mono = r#"font-family="monospace""#;
    for (outer, inner, family, size) in [
        ("", "", "sans-serif", 16.0),
        ("", mono, "monospace", 13.0),
        ("", r#"font-family="Monospace""#, "monospace", 13.0),
        (
            "",
            r#"font-family="monospace, monospace""#,
            "monospace",
            16.0,
        ),
        ("", r#"font-family="'monospace'""#, "monospace", 16.0),
        (mono, "", "monospace", 13.0),
        (mono, r#"font-family="inherit""#, "monospace", 13.0),
        (mono, r#"font-family="sans-serif""#, "sans-serif", 16.0),
        (mono, r#"font-size="2em""#, "monospace", 26.0),
        (r#"font-size="1.5em""#, mono, "monospace", 19.5),
        (
            r#"font-size="150%" font-family="monospace""#,
            r#"font-family="serif""#,
            "sans-serif",
            24.0,
        ),
        (r#"font-size="20""#, mono, "monospace", 20.0),
        (
            r#"font-size="20""#,
            r#"font-family="monospace" font-size="2em""#,
            "monospace",
            40.0,
        ),
        ("", r#"font-size="xx-small""#, "sans-serif", 9.0),
        ("", r#"font-size="x-small""#, "sans-serif", 10.0),
        ("", r#"font-size="small""#, "sans-serif", 13.0),
        ("", r#"font-size="Large""#, "sans-serif", 18.0),
        ("", r#"font-size="x-large""#, "sans-serif", 24.0),
        ("", r#"font-size="xx-large""#, "sans-serif", 32.0),
        ("", r#"font-size="xxx-large""#, "sans-serif", 48.0),
        (
            r#"font-size="20""#,
            r#"font-size="medium""#,
            "sans-serif",
            16.0,
        ),
        (
            r#"font-size="20""#,
            r#"font-size="initial""#,
            "sans-serif",
            16.0,
        ),
        (
            r#"font-size="20""#,
            r#"font-size="smaller""#,
            "sans-serif",
            20.0 / 1.2,
        ),
        (
            r#"font-size="20""#,
            r#"font-size="larger""#,
            "sans-serif",
            24.0,
        ),
        (r#"font-size="20""#, r#"font-size="-3""#, "sans-serif", 20.0),
        (mono, r#"font-size="xx-small""#, "monospace", 9.0),
        (mono, r#"font-size="x-small""#, "monospace", 10.0),
        (mono, r#"font-size="small""#, "monospace", 12.0),
        (mono, r#"font-size="large""#, "monospace", 16.0),
        (mono, r#"font-size="x-large""#, "monospace", 20.0),
        (mono, r#"font-size="xx-large""#, "monospace", 26.0),
        (mono, r#"font-size="xxx-large""#, "monospace", 39.0),
        (r#"font-size="small""#, mono, "monospace", 12.0),
    ] {
        let want = draw("", &format!(r#"font-family="{family}" font-size="{size}""#));
        assert!(draw(outer, inner) == want, "{outer} | {inner} is {size} px");
    }
}

#[test]
fn the_letter_after_many_parts_of_a_text_is_where_chromium_has_it() {
    let fonts = all_fonts();
    let draw = |width: u32, group: &str, text: &str| {
        let height = width * 3 / 20;
        let svg = format!(
            r#"<svg width="{width}" height="{height}" viewBox="0 0 200 30"><g fill="none" {group}><text y="20" {text}</text></g></svg>"#
        );
        shot(&fonts, svg.as_bytes(), 4.0, Theme::Light).unwrap()
    };
    let each = |letters: &str, count: usize| {
        let part = |c: char| format!("<tspan>{c}</tspan>");
        letters.chars().map(part).collect::<String>().repeat(count)
    };
    let gaps = format!(r#"x="4" font-size="11.3" dx="{}""#, "0.3 ".repeat(40));
    let small = r#"x="4" font-size="11.3""#;
    let precise = r#"x="4" font-size="11.3" text-rendering="geometricPrecision""#;
    let end = r#"x="180" font-size="11.3" text-anchor="end""#;
    let long = r#"x="4" font-size="8.6" textLength="170""#;
    for (width, group, attrs, body, x) in [
        (200, "", small, each("i", 40), 120.875),
        (300, "", small, each("i", 40), 120.66667),
        (140, "", small, each("i", 40), 120.96429),
        (
            200,
            r#"transform="scale(1.3 1)""#,
            r#"x="4" font-size="9.1""#,
            each("i", 40),
            98.30983,
        ),
        (300, "", precise, each("i", 40), 120.875),
        (200, "", small, "i".repeat(40), 120.59375),
        (300, "", small, "i".repeat(40), 120.53125),
        (200, "", &gaps, "i".repeat(40), 132.875),
        (200, "", r#"x="4" font-size="12""#, each("To", 12), 161.3125),
        (300, "", r#"x="4" font-size="12""#, each("To", 12), 171.25),
        (
            200,
            r#"transform="translate(100)""#,
            r#"x="-90.315625" font-size="11.3""#,
            each("i", 10),
            -61.09375,
        ),
        (200, "", end, each("i", 40), 109.84375),
        (200, "", long, "o".repeat(20), 112.9140625),
    ] {
        let last = r##"font-size="16" fill="#000">H"##;
        let split = format!("{attrs}>{body}<tspan {last}</tspan>{}", "i".repeat(20));
        let alone = format!(
            r#"x="{x}" {} {last}"#,
            if attrs == precise {
                r#"text-rendering="geometricPrecision""#
            } else {
                ""
            }
        );
        assert!(
            draw(width, group, &split) == draw(width, group, &alone),
            "{width} px, {group} {attrs}"
        );
    }
}

#[test]
fn a_letter_on_a_slope_is_drawn_like_turned_text() {
    let fonts = all_fonts();
    let slope = r##"<textPath href="#p">H</textPath>"##;
    let turned = r#"transform="translate(10 10) rotate(36.869898)""#;
    let draw = |shape: &str, attrs: &str, body: &str| {
        let text = format!(r#"<text font-size="30" {attrs}>{body}</text>"#);
        let shape = shape.replace("TEXT", &text);
        let svg = format!(
            r#"<svg width="60" height="60"><defs><path id="p" d="M10 10L90 70"/></defs>{shape}</svg>"#
        );
        shot(&fonts, svg.as_bytes(), 2.0, Theme::Light).unwrap()
    };
    for shape in [
        "TEXT",
        r#"<g fill="none" stroke="red" stroke-width="2">TEXT</g>"#,
        r#"<g fill="lime" stroke="red">TEXT</g>"#,
        r#"<g opacity=".5" fill-opacity=".5">TEXT</g>"#,
        r##"<clipPath id="c">TEXT</clipPath><rect width="60" height="60" clip-path="url(#c)"/>"##,
    ] {
        let own = draw(shape, "", slope);
        let most = |other: &Shot| {
            own.2
                .iter()
                .zip(&other.2)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
        };
        let steps = most(&draw(shape, turned, "H"));
        assert!(steps <= Some(8), "{shape}: {steps:?}");
        let empty = draw(shape, "", "");
        assert!(most(&empty) > Some(60), "{shape}");
        let outside = r##"<textPath href="#p" startOffset="-30">H</textPath>"##;
        assert!(draw(shape, r#"transform="translate(20 40)""#, outside).2 == empty.2);
    }
}

#[test]
fn text_after_a_path_has_the_baseline_that_chromium_gives_it() {
    let fonts = all_fonts();
    let draw = |body: &str| {
        let svg = format!(
            r#"<svg width="60" height="60"><defs><path id="p" d="M10 30H30"/></defs>{body}</svg>"#
        );
        shot(&fonts, svg.as_bytes(), 2.0, Theme::Light).unwrap().2
    };
    for (attrs, plain) in [
        ("", ""),
        (
            r#"dominant-baseline="hanging""#,
            r#"dominant-baseline="hanging""#,
        ),
        (r#"alignment-baseline="hanging""#, ""),
    ] {
        let after =
            format!(r##"<text><textPath href="#p">H</textPath><tspan {attrs}>x</tspan></text>"##);
        let apart = format!(r#"<text x="10" y="30">H</text><text x="30" y="30" {plain}>x</text>"#);
        assert!(draw(&after) == draw(&apart), "{attrs}");
    }
}

#[test]
fn hostile_text_on_a_path_ends_soon() {
    let fonts = Fonts::new();
    let texts = |d: &str, start: &str, body: &str, n: usize| {
        let text = format!(r##"<text><textPath href="#p"{start}>{body}</textPath></text>"##);
        format!(
            r#"<svg width="9" height="9"><path id="p" fill="none" d="M0 0{d}"/>{}</svg>"#,
            text.repeat(n)
        )
    };
    for (svg, refused) in [
        (texts(&"L9 9L0 0".repeat(12_000), "", "ab", 10_000), true),
        (texts(&"C9e9 0 0 9e9 9 9".repeat(9_000), "", "ab", 9), true),
        (
            texts(&"a9e5 9e5 0 1 1 9 9".repeat(9_000), "", "ab", 9),
            true,
        ),
        (
            texts("H3e38H-3e38", r#" startOffset="50%""#, "ab", 9),
            false,
        ),
        (texts("H9", "", &"ab".repeat(100_000), 1), false),
        (texts("", "", "ab", 9), false),
    ] {
        assert_eq!(refused_soon(&fonts, &svg), refused, "{}", &svg[..90]);
    }
}

#[test]
fn text_with_a_baseline_is_in_the_row_where_chromium_has_it() {
    let fonts = all_fonts();
    let draw = |width: u32, y: f32, group: &str, line: &str, letter: &str| {
        let svg = format!(
            r#"<svg width="{width}" height="{width}" viewBox="0 0 40 40" font-size="10"><g {group}><text x="4" y="{y}" {line}><tspan fill="none">H</tspan>{letter}</text></g></svg>"#
        );
        shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).unwrap()
    };
    let tspan = |attrs: &str| format!("<tspan {attrs}>E</tspan>");
    let plain = || "E".to_string();
    let line = |v: &str| format!(r#"dominant-baseline="{v}""#);
    let own = |v: &str| format!(r#"alignment-baseline="{v}""#);
    for (width, group, text, letter, rise) in [
        (40, "", line("middle"), plain(), 2.6875),
        (80, "", line("middle"), plain(), 5.359375),
        (40, "", line("central"), plain(), 4.0),
        (80, "", line("central"), plain(), 7.5),
        (40, "", line("hanging"), plain(), 8.796875),
        (40, "", line("mathematical"), plain(), 5.5),
        (40, "", line("text-before-edge"), plain(), 11.0),
        (40, "", line("text-after-edge"), plain(), -3.0),
        (40, "", line("ideographic"), plain(), -3.0),
        (40, "", own("mathematical"), plain(), 5.5),
        (40, "", own("after-edge"), plain(), -3.0),
        (
            40,
            r#"dominant-baseline="central""#,
            String::new(),
            plain(),
            4.0,
        ),
        (
            40,
            r#"dominant-baseline="central""#,
            line("no-change"),
            plain(),
            4.0,
        ),
        (
            40,
            r#"dominant-baseline="central""#,
            line("auto"),
            plain(),
            0.0,
        ),
        (
            40,
            r#"alignment-baseline="central""#,
            String::new(),
            plain(),
            0.0,
        ),
        (40, "", line("mathematical"), tspan(""), 6.0),
        (80, "", line("middle"), tspan(""), 5.0),
        (40, "", String::new(), tspan(&line("mathematical")), 5.5),
        (40, "", String::new(), tspan(&own("mathematical")), 6.0),
        (40, "", line("middle"), tspan(&own("hanging")), 9.0),
        (40, "", line("middle"), tspan(&line("alphabetic")), 0.3125),
        (
            40,
            "",
            line("middle"),
            tspan(&format!("{} {}", line("alphabetic"), own("hanging"))),
            8.3125,
        ),
        (
            40,
            "",
            line("mathematical"),
            format!(
                "<tspan {}>{}</tspan>",
                line("hanging"),
                tspan(&line("auto"))
            ),
            6.0,
        ),
        (
            40,
            "",
            line("middle"),
            tspan(&format!("{} {}", line("auto"), own("hanging"))),
            11.0,
        ),
        (
            40,
            "",
            own("mathematical"),
            format!("<tspan {}>{}</tspan>", own("middle"), tspan("")),
            0.0,
        ),
    ] {
        let eighths = (0..8).map(|k| 20.0 + k as f32 / 8.0);
        for y in eighths.chain([20.702, 20.815]) {
            let scale = width as f32 / 40.0;
            assert!(
                draw(width, y, group, &text, &letter)
                    == draw(width, y + rise / scale, "", "", &tspan("")),
                "{width} px, {group} {text} {letter} at {y}"
            );
        }
    }
}

#[test]
fn letter_spacing_is_one_gap_after_each_letter_in_the_size_of_its_text() {
    let fonts = all_fonts();
    let draw = |text: &str| {
        let svg = format!(r#"<svg width="200" height="40">{text}</svg>"#);
        image(&fonts, svg.as_bytes()).unwrap()
    };
    let text = |attrs: &str, word: &str| format!(r#"<text y="20" {attrs}>{word}</text>"#);
    let below = |attrs: &str| format!(r#"<g letter-spacing="4">{}</g>"#, text(attrs, "Star"));
    for (body, same) in [
        (below(r#"letter-spacing="normal""#), text("", "Star")),
        (
            below(r#"letter-spacing="50%""#),
            text(r#"letter-spacing="4""#, "Star"),
        ),
        (
            text(r#"font-size="24" letter-spacing=".25em""#, "Star"),
            text(r#"font-size="24" letter-spacing="6""#, "Star"),
        ),
        (
            text(r#"letter-spacing="4""#, "b\u{301}"),
            text("", "b\u{301}"),
        ),
    ] {
        assert!(draw(&body) == draw(&same), "{body}");
    }
}

#[test]
fn a_dash_pattern_counts_in_the_path_length_of_the_author() {
    let fonts = all_fonts();
    let draw = |shape: &str, dash: &str| {
        let svg = format!(
            r#"<svg width="220" height="220"><{shape} fill="none" stroke="red" stroke-width="4" {dash}/></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    let close = |a: &Shot, b: &Shot| {
        let pairs = || a.2.iter().zip(&b.2);
        (a.0, a.1) == (b.0, b.1) && pairs().all(|(a, b)| a.abs_diff(*b) <= 16)
    };
    for (shape, length) in [
        (r#"line x1="10" y1="10" x2="210" y2="10""#, 200.0),
        (r#"circle cx="110" cy="110" r="100""#, 627.3035f32),
        (r#"circle cx="110" cy="110" r="14""#, 87.39772),
        (r#"ellipse cx="110" cy="110" rx="40" ry="10""#, 171.25992),
        (
            r#"rect x="10" y="10" width="200" height="100" rx="12" ry="30""#,
            569.76776,
        ),
        (r#"rect x="10" y="10" width="20" height="10""#, 60.0),
        (r#"polygon points="1,1 40,3 20,60""#, 161.44206),
        (
            r#"path d="M10 10C20 0 40 90 80 20S100 100 200 50""#,
            258.23596,
        ),
        (r#"path d="M10 10Q60 90 80 20T200 60""#, 266.2685),
        (r#"path d="M10 100C76.7 100 143.3 20 210 100""#, 216.99492),
        (r#"path d="M10 10h20v30zM50 50h10v10""#, 106.05551),
    ] {
        let part = |v: f32| length / 100.0 * v;
        let own = r#"pathLength="100" stroke-dasharray="7 3" stroke-dashoffset="2""#;
        let same = format!(
            r#"stroke-dasharray="{} {}" stroke-dashoffset="{}""#,
            part(7.0),
            part(3.0),
            part(2.0)
        );
        assert!(close(&draw(shape, own), &draw(shape, &same)), "{shape}");
    }
    let line = r#"path d="M10 10H210""#;
    let dash = r#"stroke-dasharray="10""#;
    for (value, same) in [
        ("1e2", r#"stroke-dasharray="20""#),
        ("0", ""),
        ("100px", ""),
        ("-5", dash),
    ] {
        let own = format!(r#"pathLength="{value}" {dash}"#);
        assert!(draw(line, &own) == draw(line, same), "{value}");
    }
}

#[test]
fn patterns_stay_within_the_limits_of_their_svg() {
    let fonts = Fonts::new();
    let user = r#"patternUnits="userSpaceOnUse""#;
    let filled = r##"<rect width="40" height="40" fill="url(#p)"/>"##;
    let draw = |body: &str, max_decoded_bytes: u64| {
        let svg = format!(r#"<svg width="40" height="40">{body}</svg>"#);
        let url = "https://camo.githubusercontent.com/pattern";
        let html = format!(r#"<p dir="auto"><img src="{url}" alt="pattern"></p>"#);
        let mut opts = Options {
            media: Media::new([(url.to_string(), Fetched::Loaded(svg_file(svg.as_bytes())))]),
            ..Options::new(800.0, Theme::Light)
        };
        opts.limits.max_decoded_bytes = max_decoded_bytes;
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        out.list.items.iter().find_map(|i| match i {
            Item::Image { bitmap, .. } => Some(bitmap.premultiplied.clone()),
            _ => None,
        })
    };
    let room = 256 << 20;
    let red = draw(r#"<rect width="40" height="40" fill="red"/>"#, room);
    assert!(red.is_some());
    let inside = r##"<rect width="9" height="9" fill="url(#p)"/>"##.repeat(20);
    let itself = format!(
        r#"<pattern id="p" width="9" height="9" {user}><rect width="9" height="9" fill="red"/>{inside}</pattern>{filled}"#
    );
    assert!(draw(&itself, room) == red);
    let large = |content: &str, shapes: usize| {
        format!(
            r#"<pattern id="p" width="9000" height="9000" {user}>{content}</pattern>{}"#,
            filled.repeat(shapes)
        )
    };
    assert!(
        draw(
            &large(r#"<rect width="9000" height="9000" fill="red"/>"#, 1),
            room
        ) == red
    );
    assert!(draw(&large("<g/>", 100), room).is_none());
    let tile = format!(
        r#"<pattern id="p" width="40" height="40" {user}><rect width="40" height="40" fill="red"/></pattern>{}"#,
        filled.repeat(9)
    );
    assert!(draw(&tile, 10 * 80 * 80) == red);
}

#[test]
fn a_clip_has_each_of_its_shapes_and_stays_within_the_clip_around_it() {
    let fonts = Fonts::new();
    let draw = |body: &str| {
        let svg = format!(r#"<svg width="40" height="40">{body}</svg>"#);
        image(&fonts, svg.as_bytes()).unwrap()
    };
    for (body, same) in [
        (
            r##"<clipPath id="c"><rect width="9" height="9"/><rect x="20" y="20" width="9" height="9"/></clipPath><rect width="40" height="40" clip-path="url(#c)"/>"##,
            r#"<rect width="9" height="9"/><rect x="20" y="20" width="9" height="9"/>"#,
        ),
        (
            r##"<clipPath id="a"><rect width="20" height="40"/></clipPath><clipPath id="b"><rect width="40" height="20"/></clipPath><g clip-path="url(#a)"><rect width="40" height="40" clip-path="url(#b)"/></g>"##,
            r#"<rect width="20" height="20"/>"#,
        ),
    ] {
        assert!(draw(body) == draw(same), "{body}");
    }
}

#[test]
fn each_letter_of_split_text_keeps_its_own_size_and_color() {
    let fonts = all_fonts();
    let draw = |text: &str| {
        let svg = format!(
            r#"<svg width="60" height="30"><g font-family="Liberation Mono">{text}</g></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    for attrs in [r#"font-size="24""#, r#"fill="red""#] {
        let split = format!(r#"<text y="20">i<tspan {attrs}>on</tspan></text>"#);
        let apart = format!(r#"<text y="20">i</text><text x="9.6" y="20" {attrs}>on</text>"#);
        assert!(draw(&split) == draw(&apart), "{attrs}");
    }
}

#[test]
fn a_clip_in_shares_of_its_element_counts_only_what_is_drawn() {
    let fonts = Fonts::new();
    let draw = |body: &str| {
        let svg = format!(
            r#"<svg width="110" height="24"><defs><rect id="r" width="40" height="20"/><rect id="t" width="20" height="20" transform="translate(10 0) scale(2 1)"/><clipPath id="c" clipPathUnits="objectBoundingBox"><rect width=".5" height="1"/></clipPath></defs>{body}</svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    let half =
        |x: u32, width: u32| draw(&format!(r#"<rect x="{x}" width="{width}" height="20"/>"#));
    let clip = r##"clip-path="url(#c)""##;
    let rect = r##"<rect width="40" height="20"/>"##;
    let far = r##"<rect x="60" width="40" height="20" "##;
    for (body, x, width) in [
        (format!(r##"<use href="#r" x="10" {clip}/>"##), 10, 20),
        (
            format!(r##"<use href="#t" x="5" transform="translate(3 0)" {clip}/>"##),
            18,
            20,
        ),
        (
            format!(r##"<g {clip}><use href="#r" x="10" transform="translate(5 0)"/></g>"##),
            15,
            20,
        ),
        (format!("<switch {clip}>{rect}{far}/></switch>"), 0, 20),
        (
            format!(r#"<g {clip}>{rect}{far} display="none"/></g>"#),
            0,
            20,
        ),
        (
            format!(
                r#"<g {clip}><svg x="10" width="40" height="20" viewBox="0 0 20 10"><rect width="100%" height="10"/></svg></g>"#
            ),
            10,
            20,
        ),
    ] {
        assert!(draw(&body) == half(x, width), "{body}");
    }
}

#[test]
fn every_child_of_a_shared_element_counts_for_each_use() {
    let fonts = Fonts::new();
    let comments = "<!---->".repeat(100_000);
    let titles = "<title/>".repeat(40_000);
    let long = format!(r#"<g transform="{}"/>"#, "rotate(1)".repeat(100_000));
    let names: String = (0..20_000).map(|i| format!(" a{i}=''")).collect();
    let named = format!("<g{names}/>");
    for (tag, attrs) in [
        (
            r#"pattern width="9" height="9" patternUnits="userSpaceOnUse""#,
            r##"fill="url(#p)""##,
        ),
        ("linearGradient", r##"fill="url(#p)""##),
        ("clipPath", r##"clip-path="url(#p)""##),
        ("mask", r##"mask="url(#p)""##),
        ("filter", r##"filter="url(#p)""##),
    ] {
        for children in [&comments, &titles, &long, &named] {
            let shapes = format!(r#"<rect width="1" height="1" {attrs}/>"#).repeat(50_000);
            let name = tag.split(' ').next().unwrap();
            let svg = format!(
                r#"<svg width="9" height="9"><{tag} id="p">{children}</{name}>{shapes}</svg>"#
            );
            assert!(refused_soon(&fonts, &svg), "{tag}");
        }
    }
    let list = "9 ".repeat(1_000_000);
    let many = |shape: &str| shape.repeat(90_000);
    for body in [
        r#"<path d="M-1e30 0H1e30" stroke="red" stroke-width="3" stroke-dasharray="1e-9"/>"#
            .to_string(),
        format!(
            r#"<g fill="url(#{})">{}</g>"#,
            "9".repeat(2_000_000),
            many(r#"<path d="M0 0H9"/>"#)
        ),
        format!(
            r#"<g id="p"><g display="none" transform="{list}"/></g>{}"#,
            r##"<use href="#p"/>"##.repeat(30_000)
        ),
        format!(
            r#"<g stroke="red" stroke-dasharray="{list}">{}</g>"#,
            many(r#"<path d="M0 0H9"/>"#)
        ),
        format!(
            r#"<style>path{{line-height:1ex}}</style><g font-family="{}"><path stroke-width="1ch"/>{}</g>"#,
            "f,".repeat(50_000),
            many("<path/>")
        ),
    ] {
        let svg = format!(r#"<svg width="9" height="9">{body}</svg>"#);
        assert!(refused_soon(&fonts, &svg), "{}", &body[..60]);
    }
    let texts = many("<text>a</text>");
    soon(
        &fonts,
        &format!(r#"<svg><g font-family="{list}">{texts}</g></svg>"#),
    );
}

#[test]
fn a_number_with_nothing_after_its_point_is_no_number_as_in_chromium() {
    let fonts = all_fonts();
    let square = |attrs: &str| format!(r#"<rect width="20" height="20" {attrs}/>"#);
    for (dotted, same) in [
        (
            r#"<path d="M5 5H40V30L5 20V25. H9z"/>"#.to_string(),
            r#"<path d="M5 5H40V30L5 20"/>"#.to_string(),
        ),
        (square(r#"transform="translate(9. 9)""#), square("")),
        (square(r#"opacity="0.""#), square("")),
        (square(r#"style="fill-opacity:0.""#), square("")),
        (
            square(r#"stroke="red" stroke-width="9.""#),
            square(r#"stroke="red""#),
        ),
    ] {
        let draw = |body: &str| {
            let svg = format!(r#"<svg width="60" height="40">{body}</svg>"#);
            image(&fonts, svg.as_bytes()).unwrap()
        };
        assert!(draw(&dotted) == draw(&same), "{dotted}");
    }
}

#[test]
fn rules_with_a_condition_are_those_of_chromium() {
    every_channel_is_within(0, "supports");
}

#[test]
fn a_shape_on_a_line_is_where_chromium_has_it() {
    every_channel_is_within(2, "motion");
}

#[test]
fn a_shape_on_a_line_with_one_point_is_at_that_point() {
    let fonts = Fonts::new();
    let draw = |at: &str| unread(&fonts, &format!(r#"<path d="M0 0h6v3z" {at}/>"#));
    let moved = draw(r#"transform="translate(12 8)""#);
    for line in ["M12 8", "M12 8Z", "M12 8L12 8"] {
        let style = format!("offset-path:path('{line}');offset-distance:9px");
        assert!(draw(&format!(r#"style="{style}""#)) == moved, "{line}");
    }
}

#[test]
fn an_offset_that_is_invalid_in_chromium_has_no_effect() {
    let fonts = Fonts::new();
    let draw = |more: &str| {
        let style = format!("offset-path:path('M2 4L18 12');offset-distance:9px;{more}");
        unread(&fonts, &format!(r#"<path d="M0 0h6v3z" style="{style}"/>"#))
    };
    let plain = draw("");
    assert_eq!(plain.0, Vec::<String>::new());
    for invalid in [
        "offset-anchor:9px 9px 0",
        "offset-anchor:1",
        "offset-anchor:normal",
        "offset-distance:5",
        "offset-distance:auto",
        "offset-path:path('')",
        "offset-path:path('M0 0H9 bad')",
        "offset-path:path(evenodd,'M0 0H9')",
        "offset-path:path(nonzero,'M0 0H9')",
        "offset-rotate:0",
        "offset-rotate:30",
        "offset-rotate:auto 0",
        "offset-rotate:auto auto",
        "offset-rotate:auto reverse",
    ] {
        assert!(draw(invalid) == plain, "{invalid}");
    }
}

#[test]
fn an_element_with_a_css_transform_is_where_chromium_has_it() {
    let fonts = all_fonts();
    let rect = r##"x="20" y="20" width="60" height="40" fill="#080""##;
    let shape = r#"id="r" width="60" height="30""#;
    let filled = "transform-box:fill-box;transform-origin:center";
    let whole = r#"<rect width="200" height="100" clip-path="url(#c)"/>"#;
    let clip = r#"<rect x="50" y="20" width="80" height="50"/>"#;
    let same = |a: String, b: String| {
        let draw = |body: &str| {
            let svg = format!(r#"<svg width="200" height="100">{body}</svg>"#);
            let out = render(&fonts, svg.as_bytes());
            let warnings = &out.report.warnings;
            let drawn = warnings.iter().all(|w| !w.element.starts_with("svg"));
            assert!(drawn, "{svg}: {warnings:?}");
            image(&fonts, svg.as_bytes()).unwrap()
        };
        let turned = draw(&a);
        assert!(turned == draw(&b), "{a}");
        let still = a.replace("transform:rotate(90deg);", "");
        assert!(still == a || turned != draw(&still), "{a}");
    };
    for (style, attrs) in [
        ("transform:translate(30px,10%)", "translate(30 10)"),
        (
            "transform:translate(1in)scale(.5)",
            "translate(96) scale(.5)",
        ),
        (
            "transform:rotate(.25turn);transform-origin:50% 50%",
            "rotate(90 100 50)",
        ),
        (
            "transform:rotate(90deg);transform-origin:bottom right 5px",
            "rotate(90 200 100)",
        ),
        (
            "transform:rotate(90deg);transform-box:fill-box",
            "rotate(90 20 20)",
        ),
        (
            &format!("transform:rotate(90deg);{filled}"),
            "rotate(90 50 40)",
        ),
        (
            &format!("transform:translate(50%,-25%);{filled}"),
            "translate(30 -10)",
        ),
        ("transform:translate(10,20)", "translate(7)"),
        ("transform:rotate(45)", "translate(7)"),
        ("transform:none", "translate(0)"),
    ] {
        same(
            format!(r#"<rect {rect} transform="translate(7)" style="{style}"/>"#),
            format!(r#"<rect {rect} transform="{attrs}"/>"#),
        );
    }
    same(
        format!(r#"<rect {rect} transform="rotate(90)" transform-origin="50 40"/>"#),
        format!(r#"<rect {rect} transform="rotate(90 50 40)"/>"#),
    );
    same(
        format!(r#"<rect {rect} transform="rotate(90)" style="{filled}"/>"#),
        format!(r#"<rect {rect} transform="rotate(90 50 40)"/>"#),
    );
    same(
        format!(
            r##"<defs><rect {shape}/></defs><use href="#r" x="50" y="30" style="transform:rotate(90deg);{filled}"/>"##
        ),
        format!(
            r##"<defs><rect {shape}/></defs><use href="#r" x="50" y="30" transform="rotate(90 30 15)"/>"##
        ),
    );
    same(
        format!(
            r##"<defs><rect {shape} style="transform:rotate(90deg);{filled}"/></defs><use href="#r" x="50" y="30"/>"##
        ),
        format!(
            r##"<defs><rect {shape} transform="rotate(90 30 15)"/></defs><use href="#r" x="50" y="30"/>"##
        ),
    );
    same(
        format!(
            r#"<g style="transform:scale(2);{filled}"><rect {rect}/><rect x="80" y="20" width="40" height="20"/></g>"#
        ),
        format!(
            r#"<g transform="translate(-70 -40) scale(2)"><rect {rect}/><rect x="80" y="20" width="40" height="20"/></g>"#
        ),
    );
    for (child, turned) in [
        (
            format!(r#"<clipPath id="c" style="transform:rotate(90deg);{filled}">{clip}</clipPath>"#),
            format!(r#"<clipPath id="c" transform="rotate(90 90 45)">{clip}</clipPath>"#),
        ),
        (
            format!(r#"<clipPath id="c"><rect x="50" y="20" width="80" height="50" style="transform:rotate(90deg);{filled}"/></clipPath>"#),
            r#"<clipPath id="c"><rect x="50" y="20" width="80" height="50" transform="rotate(90 90 45)"/></clipPath>"#.to_string(),
        ),
        (
            format!(r##"<defs><rect {shape} style="transform:rotate(90deg);{filled}"/></defs><clipPath id="c"><use href="#r" x="9"/></clipPath>"##),
            format!(r##"<defs><rect {shape} transform="rotate(90 30 15)"/></defs><clipPath id="c"><use href="#r" x="9"/></clipPath>"##),
        ),
    ] {
        same(format!("{child}{whole}"), format!("{turned}{whole}"));
    }
    let pairs = "<tspan>A</tspan><tspan>V</tspan>".repeat(3);
    let text = format!(r#"<text x="80" y="55" font-size="12">{pairs}</text>"#);
    for (style, first, last) in [("", 80, 121), ("transform:scale(2.7);", 42, 161)] {
        let svg =
            format!(r#"<svg width="200" height="100"><g style="{style}{filled}">{text}</g></svg>"#);
        let (w, _, px) = shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).unwrap();
        let ink = (0..px.len() / 4).filter(|i| px[i * 4] < 128);
        let columns: Vec<usize> = ink.map(|i| i % w as usize).collect();
        let ends = (
            *columns.iter().min().unwrap(),
            *columns.iter().max().unwrap(),
        );
        assert_eq!(ends, (first, last), "{style}");
    }
}

#[test]
fn an_image_shows_one_moment_and_an_svg_in_it_its_first() {
    let fonts = all_fonts();
    let styled = r#"<style>@keyframes k{from{fill:#f00}to{fill:#00f}}rect{animation:k 17s linear infinite}</style><rect width="20" height="20"/>"#;
    let timed = r##"<rect width="20" height="20" fill="#f00"/><path fill="#00f"><animate attributeName="d" values="M0 0H0V20H0z;M0 0H40V20H0z" dur="17s" repeatCount="indefinite"/></path>"##;
    for (body, at_the_moment) in [(styled, [128, 0, 128, 255]), (timed, [0, 0, 255, 255])] {
        let moving = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20">{body}</svg>"#
        );
        let inner = BASE64.encode(&moving);
        let outer = format!(
            r#"<svg width="20" height="20"><image width="20" height="20" href="data:image/svg+xml;base64,{inner}"/></svg>"#
        );
        for (svg, color) in [(moving, at_the_moment), (outer, [255, 0, 0, 255])] {
            let (_, _, px) = image(&fonts, svg.as_bytes()).unwrap();
            assert!(px.chunks(4).all(|p| p == color), "{svg}: {:?}", &px[..4]);
        }
    }
}

#[test]
fn bolder_and_lighter_step_to_the_weights_of_chromium() {
    let fonts = all_fonts();
    let draw = |steps: &[&str]| {
        let open: String = steps
            .iter()
            .map(|w| format!(r#"<g font-weight="{w}">"#))
            .collect();
        let svg = format!(
            r#"<svg width="200" height="60">{open}<text x="4" y="44" font-size="30">Ham</text>{}</svg>"#,
            "</g>".repeat(steps.len())
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    let (regular, bold) = (draw(&["400"]), draw(&["700"]));
    assert!(regular != bold);
    for (steps, is_bold) in [
        (&["100", "bolder"] as &[&str], false),
        (&["349", "bolder"], false),
        (&["349", "bolder", "bolder"], true),
        (&["350", "bolder"], true),
        (&["549", "bolder", "lighter"], false),
        (&["550", "bolder", "lighter"], true),
        (&["900", "bolder", "lighter"], true),
        (&["800", "lighter"], true),
        (&["750", "lighter"], true),
        (&["749", "lighter"], false),
        (&["750", "lighter", "lighter"], false),
        (&["550", "lighter", "bolder"], true),
        (&["549", "lighter", "bolder"], false),
    ] {
        let drawn = draw(steps);
        assert!(
            drawn
                == if is_bold {
                    bold.clone()
                } else {
                    regular.clone()
                },
            "{steps:?}"
        );
    }
}

#[test]
fn a_letter_size_without_a_unit_counts_where_chromium_reads_it() {
    let fonts = all_fonts();
    let draw = |css: &str, text: &str| {
        let svg = format!(
            r#"<svg width="200" height="60"><style>{css}</style><g font-size="24" letter-spacing="2"><text x="4" y="44" {text}>Ham</text></g></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    for (name, first, value, rule, style) in [
        ("font-size", "20", "30", "20", "30"),
        ("font-size", "20", "30px", "30", "30"),
        ("font-size", "20", "0", "0", "0"),
        ("font-size", "20", "-5px", "20", "20"),
        ("font-size", "20", "big", "20", "20"),
        ("font-size", "20", "150%", "36", "36"),
        ("font-size", "20", "math", "24", "24"),
        ("letter-spacing", "5", "9", "5", "9"),
        ("letter-spacing", "5", "9px", "9", "9"),
        ("letter-spacing", "5", "0", "0", "0"),
        ("letter-spacing", "5", "-2", "5", "-2"),
        ("letter-spacing", "5", "-2px", "-2", "-2"),
        ("letter-spacing", "5", "NORMAL", "0", "0"),
        ("letter-spacing", "5", "wide", "5", "5"),
    ] {
        let css = format!("{name}:{first}px;{name}:{value}");
        let in_rule = draw(&format!("text{{{css}}}"), "");
        assert_eq!(
            in_rule,
            draw("", &format!(r#"{name}="{rule}""#)),
            "{css} in a rule"
        );
        let in_style = draw("", &format!(r#"style="{css}""#));
        assert_eq!(
            in_style,
            draw("", &format!(r#"{name}="{style}""#)),
            "{css} in a style"
        );
    }
}

#[test]
fn an_important_font_keeps_its_parts() {
    let fonts = all_fonts();
    let draw = |css: &str| {
        let svg = format!(
            r#"<svg width="200" height="60"><style>{css}</style><text class="a" x="4" y="44">Ham</text></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    for (css, same) in [
        (
            ".a{font:30px serif!important}.a{font:12px sans-serif}",
            "30px serif",
        ),
        (
            ".a{font:30px serif!important}.a{font-size:12px}",
            "30px serif",
        ),
        (
            ".a{font-size:30px!important}.a{font:12px serif}",
            "30px serif",
        ),
        (".a{font-size:30px!important;font:12px serif}", "30px serif"),
        (".a{font:12px serif!important;font-size:30px}", "12px serif"),
        (
            ".a{font:12px serif!important}.a{font-size:30px!important}",
            "30px serif",
        ),
        (
            "@keyframes k{from,to{font-size:12px}}.a{font:30px serif!important;animation:k 9s}",
            "30px serif",
        ),
    ] {
        assert!(draw(css) == draw(&format!(".a{{font:{same}}}")), "{css}");
    }
}

#[test]
fn a_shape_with_its_sides_in_css_is_where_chromium_has_it() {
    let fonts = Fonts::new();
    let draw = |css: &str, body: &str| {
        let svg = format!(
            r##"<svg width="200" height="100"><style>{css}</style><g font-size="10" fill="#080">{body}</g></svg>"##
        );
        let warnings = render(&fonts, svg.as_bytes()).report.warnings;
        let drawn = warnings.iter().all(|w| !w.element.starts_with("svg"));
        assert!(drawn, "{svg}: {warnings:?}");
        image(&fonts, svg.as_bytes()).unwrap()
    };
    let blank = draw("", "");
    let rect = r#"<rect x="3" y="4" width="10" height="12"/>"#;
    let round = r#"<rect width="60" height="40" rx="4"/>"#;
    let inner =
        r#"<svg id="s" x="5" y="6" width="100" height="60"><rect width="50%" height="50%"/></svg>"#;
    let twice = r##"<defs><path id="p" d="M0 0H9V9z"/></defs><use href="#p" x="3" y="4"/>"##;
    for (css, body, same) in [
        (
            "rect{x:30px;y:50%;width:2em;height:1in}",
            rect,
            r#"<rect x="30" y="50" width="20" height="96"/>"#,
        ),
        (
            "rect{x:30;y:-5;width:30;height:-5px}",
            rect,
            r#"<rect x="30" y="-5" width="10" height="12"/>"#,
        ),
        (
            "rect{x:auto;y:unset;width:50%;height:30PX}",
            rect,
            r#"<rect x="3" width="100" height="30"/>"#,
        ),
        (
            "rect{width:60px;height:var(--h,30px)}",
            r#"<rect/>"#,
            r#"<rect width="60" height="30"/>"#,
        ),
        (
            "",
            r#"<rect style="width:60;height:30"/>"#,
            r#"<rect width="60" height="30"/>"#,
        ),
        (
            "rect{rx:9px}",
            round,
            r#"<rect width="60" height="40" rx="9"/>"#,
        ),
        ("rect{rx:-3px}", round, round),
        (
            "rect{rx:auto;ry:8px}",
            round,
            r#"<rect width="60" height="40" rx="8"/>"#,
        ),
        (
            "circle{cx:50%;cy:2em;r:10%}",
            r#"<circle r="3"/>"#,
            r#"<circle cx="100" cy="20" r="15.811388"/>"#,
        ),
        (
            "circle{r:auto}",
            r#"<circle r="30"/>"#,
            r#"<circle r="30"/>"#,
        ),
        (
            "ellipse{rx:auto}",
            r#"<ellipse cx="40" cy="40" rx="6" ry="8"/>"#,
            r#"<circle cx="40" cy="40" r="8"/>"#,
        ),
        (
            "",
            r#"<ellipse cx="40" cy="40" rx="6"/>"#,
            r#"<circle cx="40" cy="40" r="6"/>"#,
        ),
        ("use{x:30px}", twice, r#"<path d="M30 4H39V13z"/>"#),
        (
            "#s{x:20px;width:50px}",
            inner,
            r#"<rect x="5" y="6" width="25" height="30"/>"#,
        ),
        (
            "#s{width:auto}",
            inner,
            r#"<rect x="5" y="6" width="100" height="30"/>"#,
        ),
    ] {
        let shape = draw(css, body);
        assert!(shape != blank, "{css} {body}");
        assert!(shape == draw("", same), "{css} {body}");
    }
    let sized = |style: &str| {
        let svg = format!(
            r#"<svg width="200" height="100"><rect width="60" height="30" style="{style}"/></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    assert!(sized("width:round(9px,2px)") == sized(""));
    assert!(sized("width:calc(9px)") == sized("width:9px"));
    assert!(sized("width:9px") != sized(""));
}

#[test]
fn a_declaration_without_a_value_keeps_the_inherited_one() {
    let fonts = Fonts::new();
    let draw = |inherited: &str, style: &str| {
        let svg = format!(
            r##"<svg width="99" height="20"><g stroke="#080" {inherited}><path d="M0 9H99" style="{style}"/></g></svg>"##
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    for (prop, inherited, own) in [
        ("stroke", "red", "blue"),
        ("stroke-dasharray", "4", "9"),
        ("stroke-width", "4", "9"),
        ("visibility", "hidden", "visible"),
    ] {
        let attr = format!(r#"{prop}="{inherited}""#);
        let attr = if prop == "stroke" { "" } else { &attr };
        let kept = draw(attr, "");
        assert!(
            draw(attr, &format!("{prop}:{own};{prop}:var(--none)")) == kept,
            "{prop}"
        );
        assert!(
            draw(attr, &format!("{prop}:var(--none,{own})")) != kept,
            "{prop}"
        );
    }
}

#[test]
fn the_stroke_is_under_the_fill_where_chromium_has_it() {
    off_from_chromium("paint-order", |name, _, _, off| {
        let far = off.iter().filter(|off| **off > 8).count();
        assert!(far * 1000 <= off.len(), "{name}: {far} px over 8 levels");
    });
}

#[test]
fn the_box_of_a_curve_is_that_of_chromium() {
    off_from_chromium("boxes", |name, _, _, off| {
        let far = off.iter().filter(|off| **off > 8).count();
        assert!(far * 200 <= off.len(), "{name}: {far} px over 8 levels");
    });
}

#[test]
fn the_root_selector_is_as_strong_as_a_class() {
    let fonts = Fonts::new();
    let fill = |css: &str| {
        let svg = format!(
            r#"<svg class="a" width="9" height="9"><style>{css}</style><rect width="9" height="9"/></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap().2[..3].to_vec()
    };
    let green = fill(":root{fill:#080}");
    assert!(green != fill(""));
    assert_eq!(fill(":root{--c:#080}rect{fill:var(--c)}"), green);
    assert_eq!(fill(":root{fill:#080}svg{fill:red}"), green);
    assert_eq!(fill(".a{fill:red}:root{fill:#080}"), green);
    assert_eq!(fill(":root{fill:#080}rect:root{fill:red}"), green);
    assert_eq!(fill(".a:root{fill:#080}:root{fill:red}"), green);
}

#[test]
fn a_selector_with_several_parts_has_the_elements_of_chromium() {
    let fonts = Fonts::new();
    let body = r#"<g class="a" id="i"><rect/><rect class="b" x="8"/><g><rect class="b" x="16"/></g></g><rect x="24"/><g><rect class="b" x="32"/><svg><rect x="40"/></svg></g><rect class="a b" x="48"/><rect x="56"/>"#
        .replace("<rect", r#"<rect width="8" height="8""#);
    for (selector, elements) in [
        ("g rect", "xxx.xx.."),
        ("g>rect", "xxx.x..."),
        ("g > rect", "xxx.x..."),
        ("g g rect", "..x....."),
        ("g>g>rect", "..x....."),
        ("svg svg rect", ".....x.."),
        ("svg>rect", "...x.xxx"),
        (":root>g .b", ".xx.x..."),
        (".a .b", ".xx....."),
        (".a>.b", ".x......"),
        ("#i rect", "xxx....."),
        ("#i>g>.b", "..x....."),
        ("g+rect", "...x..x."),
        ("g + rect.b", "......x."),
        ("g~rect", "...x..xx"),
        ("g ~ .b", "......x."),
        ("g~g rect", "....xx.."),
        ("rect+rect", ".x.....x"),
        ("rect + rect + rect", "........"),
        ("rect+g rect", "..x.xx.."),
        (".b+rect", ".......x"),
        ("* * * rect", "..x..x.."),
        ("rect rect", "........"),
        ("g\n\trect", "xxx.xx.."),
        (".a+rect~rect", "......xx"),
        ("g > > rect", "........"),
        ("> rect", "........"),
        ("g rect >", "........"),
    ] {
        let svg = format!(
            r#"<svg width="64" height="8"><style>{selector}{{fill:#fff}}</style>{body}</svg>"#
        );
        let warnings = render(&fonts, svg.as_bytes()).report.warnings;
        let unread = warnings.iter().any(|w| w.element == "svg[selector]");
        assert!(!unread, "{selector}");
        let (_, _, rgba) = image(&fonts, svg.as_bytes()).unwrap();
        let drawn: String = (0..8)
            .map(|k| {
                if rgba[(k * 16 + 8) * 4] > 127 {
                    'x'
                } else {
                    '.'
                }
            })
            .collect();
        assert_eq!(drawn, elements, "{selector}");
    }
}

#[test]
fn the_parts_of_a_selector_add_up_to_its_strength() {
    let fonts = Fonts::new();
    let fill = |css: &str| {
        let svg = format!(
            r#"<svg width="9" height="9"><style>{css}</style><g class="a" id="i"><rect class="b" width="9" height="9"/></g></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap().2[..3].to_vec()
    };
    let green = fill("rect{fill:#080}");
    let classes = ".b".repeat(300);
    for css in [
        &format!("#i rect{{fill:#080}}{classes}{{fill:red}}"),
        "g rect{fill:#080}rect{fill:red}",
        ".a .b{fill:#080}.b{fill:red}g rect{fill:red}",
        "#i rect{fill:#080}.a .b{fill:red}",
        "g rect{fill:red}svg rect{fill:#080}",
        ".b{fill:#080}svg>g>rect{fill:red}",
    ] {
        assert_eq!(fill(css), green, "{css}");
    }
}

#[test]
fn the_short_form_font_has_the_parts_of_chromium() {
    let fonts = all_fonts();
    let draw = |css: &str| {
        let svg = format!(
            r#"<svg width="160" height="40"><style>text{{{css}}}</style><g font-family="sans-serif" font-size="14" font-style="italic" font-weight="600"><text y="30">Rag 14</text></g></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap().2
    };
    for (font, [style, weight, size, family]) in [
        ("700 24px monospace", ["normal", "700", "24px", "monospace"]),
        ("italic 9px serif", ["italic", "400", "9px", "serif"]),
        (
            "28px Georgia, 'Times New Roman', serif",
            [
                "normal",
                "400",
                "28px",
                "Georgia, \"Times New Roman\", serif",
            ],
        ),
        ("12px/1.5 monospace", ["normal", "400", "12px", "monospace"]),
        ("12px / 2 monospace", ["normal", "400", "12px", "monospace"]),
        (
            "12px/20px monospace",
            ["normal", "400", "12px", "monospace"],
        ),
        (
            "normal normal normal normal 20px monospace",
            ["normal", "400", "20px", "monospace"],
        ),
        (
            "italic bold 20px monospace",
            ["italic", "700", "20px", "monospace"],
        ),
        (
            "bold italic 20px sans-serif",
            ["italic", "700", "20px", "sans-serif"],
        ),
        (
            "oblique 10deg 20px sans-serif",
            ["italic", "400", "20px", "sans-serif"],
        ),
        ("650 20px monospace", ["normal", "650", "20px", "monospace"]),
        (
            "400.5 20px sans-serif",
            ["normal", "400", "20px", "sans-serif"],
        ),
        (
            "bolder 20px monospace",
            ["normal", "900", "20px", "monospace"],
        ),
        (
            "BOLD 20PX MONOSPACE",
            ["normal", "700", "20px", "monospace"],
        ),
        ("0 monospace", ["normal", "400", "0px", "monospace"]),
        ("2em monospace", ["normal", "400", "28px", "monospace"]),
        ("200% monospace", ["normal", "400", "28px", "monospace"]),
        ("x-large monospace", ["normal", "400", "20px", "monospace"]),
        (
            "smaller monospace",
            ["normal", "400", "11.6667px", "monospace"],
        ),
        ("medium monospace", ["normal", "400", "13px", "monospace"]),
        (
            "16pt monospace",
            ["normal", "400", "21.3333px", "monospace"],
        ),
        (
            "20px\"Liberation Mono\"",
            ["normal", "400", "20px", "\"Liberation Mono\""],
        ),
        (
            "20px 'a, b', monospace",
            ["normal", "400", "20px", "\"a, b\", monospace"],
        ),
        (
            "20px --x, monospace",
            ["normal", "400", "20px", "\"--x\", monospace"],
        ),
        ("initial", ["normal", "400", "16px", "\"Times New Roman\""]),
        ("unset", ["italic", "600", "14px", "sans-serif"]),
    ] {
        let parts = format!(
            "font-style:{style};font-weight:{weight};font-size:{size};font-family:{family}"
        );
        assert!(draw(&format!("font:{font}")) == draw(&parts), "{font}");
    }
    let none = draw("");
    for invalid in [
        "12px/ monospace",
        "12px/-1 monospace",
        "normal normal normal normal normal 20px monospace",
        "bold bold 20px monospace",
        "italic 10deg 20px sans-serif",
        "50% 20px sans-serif",
        "0 20px monospace",
        "1001 20px monospace",
        "20 monospace",
        "bold 20 monospace",
        "20px",
        "monospace",
        "-20px monospace",
        "5furlongs monospace",
        "20px 3D, monospace",
        "20px monospace,",
        "20px , monospace",
        "20px monospace serif",
        "20px inherit, monospace",
        "inherit 20px monospace",
        "none",
        "20px monospace bold",
    ] {
        assert!(draw(&format!("font:{invalid}")) == none, "{invalid}");
    }
}

#[test]
fn the_short_form_font_is_in_the_cascade_like_its_parts() {
    let fonts = all_fonts();
    let draw = |rule: &str, attributes: &str| {
        let svg = format!(
            r#"<svg width="160" height="40"><style>text{{{rule}}}</style><g font-family="sans-serif" font-size="14"><text y="16" {attributes}>Rag 14</text><text y="36" {attributes}>Rag 14</text></g></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap().2
    };
    let mono = |size: u32| draw(&format!("font-family:monospace;font-size:{size}px"), "");
    let (small, large) = (mono(12), mono(20));
    for (rule, attributes, want) in [
        ("font:20px monospace;font-size:12px", "", &small),
        (
            "font-size:12px;font-weight:bold;font:20px monospace",
            "",
            &large,
        ),
        ("font:italic 12px serif;font:20px monospace", "", &large),
        ("font:20px monospace;font:italic", "", &large),
        (
            "font:20px monospace",
            "font-size='12' font-weight='bold'",
            &large,
        ),
        ("font:20px monospace", "style='font-size:12px'", &small),
        (
            "font-size:12px;font-style:italic",
            "style='font:20px monospace'",
            &large,
        ),
        (
            "--f:20px monospace;font:var(--f)",
            "font-weight='bold'",
            &large,
        ),
        (
            "--f:20px monospace;font:var(--f);font-size:12px",
            "",
            &small,
        ),
        (
            "--f:20px monospace;font-size:12px;font:var(--f)",
            "",
            &large,
        ),
        ("--f:20px;font-weight:bold;font:var(--f)", "", &draw("", "")),
        (
            "--f:20px monospace;font:var(--f)",
            "font-size='var(--s,12px)'",
            &large,
        ),
        ("font-variant:small-caps;font:20px monospace", "", &large),
        ("", "font='20px monospace'", &draw("", "")),
    ] {
        assert!(draw(rule, attributes) == *want, "{rule} {attributes}");
    }
}

#[test]
fn hostile_custom_properties_end_soon() {
    let fonts = Fonts::new();
    let names =
        |n: usize, value: &str| -> String { (0..n).map(|i| format!("--a{i}:{value};")).collect() };
    let shapes = |n: usize| r#"<rect class="a" width="9" height="9"/>"#.repeat(n);
    let wide = "x".repeat(200_000);
    let depth = 100;
    let open: String = [
        "clip-path",
        "clip-rule",
        "color",
        "cx",
        "cy",
        "display",
        "fill",
        "filter",
        "font-size",
        "height",
        "mask",
        "opacity",
        "r",
        "rx",
        "ry",
        "stroke",
        "transform",
        "width",
        "x",
        "y",
    ]
    .map(|name| format!("{name}:var(--b);"))
    .concat();
    for (css, body) in [
        (
            format!(".a{{{}fill:var(--a1)}}", names(20_000, "red")),
            shapes(10_000),
        ),
        (
            format!(".a{{{}}}", names(40_000, "red!important")),
            shapes(90_000),
        ),
        (
            format!(":root{{--a:{wide}}}.a{{fill:var(--a)}}"),
            shapes(20_000),
        ),
        (
            format!(".a{{fill:{}}}", "var(--b,".repeat(100_000)),
            shapes(9),
        ),
        (format!(".a{{fill:{wide}var(--b)}}"), shapes(20_000)),
        (
            format!(".a{{--{wide}:1;fill:var(--{wide})}}"),
            shapes(20_000),
        ),
        (format!(".a{{{open}}}"), shapes(90_000)),
        (
            ".a{fill:var(--b)}".to_string(),
            format!(
                "{}{}{}",
                r#"<g style="--c:1">"#.repeat(depth),
                shapes(40_000),
                "</g>".repeat(depth)
            ),
        ),
    ] {
        let svg = format!(r#"<svg width="9" height="9"><style>{css}</style>{body}</svg>"#);
        soon(&fonts, &svg);
    }
}

#[test]
fn hostile_animations_end_soon() {
    let fonts = Fonts::new();
    let many = |css: &str, n: usize| {
        let shapes = r#"<g class="a"/>"#.repeat(n);
        format!(r#"<svg width="9" height="9"><style>{css}</style>{shapes}</svg>"#)
    };
    let timed = |value: &str, n: usize| {
        let run = r#"dur="17s" repeatCount="indefinite""#;
        let animate =
            format!(r#"<animate attributeName="d" values="M0 0{value};M9 9{value}" {run}/>"#);
        format!(
            r#"<svg width="9" height="9"><path>{}</path></svg>"#,
            animate.repeat(n)
        )
    };
    let after = |begin: &str, n: usize| {
        let fade = r#"<animate attributeName="opacity" values="0;1" dur=".001ms""#;
        let waits = format!(r#"{fade} begin="{begin}"/>"#).repeat(n);
        format!(r#"<svg width="9" height="9"><g>{fade} id="a" begin="0;a.end"/>{waits}</g></svg>"#)
    };
    let long = "translate(1px,1px) ".repeat(1_000);
    let names = |n: usize| "a,".repeat(n) + "a";
    let nested =
        r#"<g style="transform-box:fill-box;transform-origin:center;transform:rotate(1deg)">"#;
    let list = "scale(2)".repeat(16_000);
    let prefixed = "-webkit-opacity:0;".repeat(20_000);
    for svg in [
        many(&format!("@keyframes a{{from,to{{transform:{long}}}}}.a{{animation:a 9s infinite}}"), 4_000),
        many(&format!("@keyframes b{{to{{opacity:0}}}}.a{{animation-name:{}}}", names(50_000)), 2_000),
        many(&format!("@keyframes a{{50%{{opacity:0}}}}.a{{transform:{long};animation-duration:9s;animation-name:{}}}", names(10_000)), 9),
        many(&format!("@keyframes b{{to{{opacity:0}}}}.a{{animation:{}}}", names(500_000)), 1),
        many(&format!("@keyframes a{{to{{{prefixed}opacity:0}}}}.a{{animation:a 9s}}"), 1),
        many(&format!("@keyframes b{{from,to{{transform:{list}}}}}@keyframes a{{50%{{transform:none}}}}.a{{animation:9s b,{}}}", "9s a,".repeat(1_500) + "a"), 1),
        timed(&"M1e38 1e38L9 9".repeat(20), 30_000),
        timed(&"L1e38 1e38".repeat(20_000), 9),
        timed(&"0;".repeat(200_000), 9),
        after("a.end", 1),
        after("a.end;a.begin+1s", 1_800),
        after(&"a.end;".repeat(1_000), 80),
        after(&"0;".repeat(200_000), 2),
    ] {
        soon(&fonts, &svg);
    }
    let nested = format!(
        r#"<svg width="9" height="9">{}<rect width="9" height="9"/>{}</svg>"#,
        nested.repeat(24),
        "</g>".repeat(24)
    );
    assert!(!refused_soon(&fonts, &nested));
}

fn texels(w: u32, h: u32) -> Vec<u8> {
    (0..w * h).map(|k| (k * 50 % 251) as u8).collect()
}

fn small_png(w: u32, h: u32) -> String {
    let mut picture = Vec::new();
    let mut encoder = png::Encoder::new(&mut picture, w, h);
    encoder.set_color(png::ColorType::Grayscale);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&texels(w, h)).unwrap();
    writer.finish().unwrap();
    BASE64.encode(picture)
}

fn refused_soon(fonts: &Fonts, svg: &str) -> bool {
    missing(&soon(fonts, svg))
}

fn soon(fonts: &Fonts, svg: &str) -> Rendered {
    let start = ThreadTime::now();
    let out = render(fonts, svg.as_bytes());
    assert!(start.elapsed().as_secs() < 5, "{}", &svg[..90]);
    out
}

fn web_font(name: &str) -> Vec<u8> {
    let svg = String::from_utf8(read("tests/fixtures/svg/web-fonts.svg")).unwrap();
    let rule = svg.split("@font-face").find(|rule| rule.contains(name));
    let data = rule.unwrap().split("base64,").nth(1).unwrap();
    BASE64.decode(data.split(')').next().unwrap()).unwrap()
}

fn with_font(font: &[u8], rule: &str, text: &str) -> String {
    let data = BASE64.encode(font);
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="90" height="30"><style>@font-face{{font-family:Own;src:url(data:font/woff;base64,{data});{rule}}}</style><g font-family="Own">{text}</g></svg>"#
    )
}

fn packed(font: &[u8], more: usize) -> Vec<u8> {
    let number = |at: usize| u32::from_be_bytes(font[at..at + 4].try_into().unwrap()) as usize;
    let count = number(4) >> 16;
    let entries = (0..count).map(|i| 12 + 16 * i);
    let mut tables: Vec<([u8; 4], Vec<u8>)> = entries
        .map(|at| {
            let from = number(at + 8);
            let table = font[from..from + number(at + 12)].to_vec();
            (font[at..at + 4].try_into().unwrap(), table)
        })
        .collect();
    tables.push((*b"zzzz", vec![0; more]));
    let head = 44 + 20 * tables.len();
    let (mut out, mut body) = (b"wOFF".to_vec(), Vec::new());
    out.extend_from_slice(&font[..4]);
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(tables.len() as u16).to_be_bytes());
    out.resize(44, 0);
    for (name, table) in tables {
        let small = fdeflate::compress_to_vec(&table);
        let data = if small.len() < table.len() {
            &small
        } else {
            &table
        };
        out.extend_from_slice(&name);
        for n in [head + body.len(), data.len(), table.len(), 0] {
            out.extend_from_slice(&(n as u32).to_be_bytes());
        }
        body.extend_from_slice(data);
    }
    out.extend_from_slice(&body);
    out
}

#[test]
fn a_font_that_sosie_cannot_use_leaves_a_warning_and_text_in_noto_sans() {
    let fonts = all_fonts();
    let word = r#"<text y="20">Star</text>"#;
    let elements = |svg: &str| -> Vec<String> {
        let found = render(&fonts, svg.as_bytes()).report.warnings;
        let found = found.into_iter().map(|w| w.element);
        found.filter(|e| e.starts_with("svg")).collect()
    };
    let draw = |svg: &str| image(&fonts, svg.as_bytes()).unwrap();
    let (woff, plain) = (web_font("Hand"), web_font("Type"));
    let sans = draw(&format!(r#"<svg width="90" height="30">{word}</svg>"#));
    for font in [&woff, &plain] {
        let svg = with_font(font, "font-weight:normal", word);
        assert_eq!(elements(&svg), [""; 0]);
        assert!(draw(&svg) != sans);
        let digits = svg.replace(
            "<text",
            r#"<text style="font-variant-numeric:tabular-nums""#,
        );
        assert_eq!(elements(&digits), ["svg[font-variant-numeric]"]);
    }
    let own = draw(&with_font(&plain, "", word));
    assert!(own == draw(&with_font(&packed(&plain, 9_000), "", word)));
    for (family, same) in [("Missing, own", &own), ("Noto Sans, Own", &sans)] {
        let svg = with_font(&plain, "", word).replace("\"Own\"", &format!("\"{family}\""));
        assert!(draw(&svg) == *same, "{family}");
    }
    for (first, last) in [(&woff, &plain), (&plain, &woff)] {
        let data = BASE64.encode(first);
        let rule =
            format!("<style>@font-face{{font-family:Own;src:url(data:font/woff;base64,{data})}}");
        let one = with_font(last, "", word);
        assert!(draw(&one.replace("<style>", &rule)) == draw(&one));
    }
    let slanted = word.replace("<text", "<text font-style=\"italic\"");
    let svg = with_font(&woff, "", &slanted);
    assert_eq!(elements(&svg), ["svg[@font-face]"]);
    let second = [&b"wOF2"[..], &woff[4..]].concat();
    let mut short = packed(&plain, 9_000);
    let last = 44 + 20 * (usize::from(short[13]) - 1) + 12;
    short[last..last + 4].copy_from_slice(&9_004u32.to_be_bytes());
    let mut large = woff.clone();
    large[56..60].copy_from_slice(&(2u32 << 20).to_be_bytes());
    for (what, font, rule) in [
        ("WOFF 2", &second, ""),
        ("cut", &woff[..woff.len() / 2].to_vec(), ""),
        ("empty", &Vec::new(), ""),
        ("short table", &short, ""),
        ("too large", &large, ""),
        ("too large inside", &packed(&plain, 2 << 20), ""),
        (
            "too large outside",
            &[&plain[..], &vec![0; 2 << 20]].concat(),
            "",
        ),
        ("bold only", &woff, "font-weight:700"),
        ("some letters", &woff, "unicode-range:U+0-7F"),
    ] {
        let svg = with_font(font, rule, word);
        assert_eq!(elements(&svg), ["svg[@font-face]"], "{what}");
        assert!(draw(&svg) == sans, "{what}");
    }
    let five = "@font-face{font-family:Other;src:url(data:font/woff;base64,AAAA)}".repeat(4);
    let svg = with_font(&woff, "", word).replace("<style>", &format!("<style>{five}"));
    assert_eq!(elements(&svg), ["svg[@font-face]"]);
}

#[test]
fn bold_text_in_an_embedded_font_is_as_bold_turned_and_in_large_units() {
    let fonts = all_fonts();
    let font = web_font("Hand");
    let ink = |weight: u16, size: u16, place: &str| -> f64 {
        let text = format!(
            r#"<text y="5" text-anchor="middle" transform="translate(45 15) {place}" font-size="{size}" font-weight="{weight}">Star</text>"#
        );
        let (_, _, pixels) = image(&fonts, with_font(&font, "", &text).as_bytes()).unwrap();
        let dark = pixels.as_chunks::<4>().0.iter().map(|p| 255 - p[0]);
        dark.map(f64::from).sum()
    };
    let gain = |size, place| ink(700, size, place) / ink(400, size, place);
    for (one, other) in [
        ((12, ""), (12, "rotate(90)")),
        (
            (1_000, "rotate(90) scale(.012)"),
            (4_000, "rotate(90) scale(.003)"),
        ),
    ] {
        let (a, b) = (gain(one.0, one.1), gain(other.0, other.1));
        assert!(
            a > 1.1 && (a - b).abs() < 0.05,
            "{one:?} {a}, {other:?} {b}"
        );
    }
}

#[test]
fn a_changed_font_ends_soon_without_a_panic() {
    let fonts = Fonts::new();
    let text = r#"<text y="20">Star History</text><text y="20" font-weight="700" transform="rotate(9)">Repo (12)</text>"#;
    let mut seed = 7u32;
    let mut random = |below: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % below
    };
    for font in [web_font("Hand"), web_font("Type")] {
        for round in 0..400 {
            let mut font = font.clone();
            for _ in 0..1 + round % 5 {
                let at = random(font.len());
                font[at] = [0, 0xff, 0x7f, 0x80, random(256) as u8][random(5)];
            }
            if round % 9 == 0 {
                font.truncate(random(font.len()));
            }
            soon(&fonts, &with_font(&font, "", text));
        }
    }
}

#[test]
fn every_text_in_its_own_font_counts() {
    let fonts = Fonts::new();
    let woff = web_font("Hand");
    let sizes = |attrs: &str| -> String {
        let text = |i| {
            format!(
                r#"<text y="20" font-size="{}" {attrs}>Star</text>"#,
                i as f32 / 99.0
            )
        };
        (99..1_600).map(text).collect()
    };
    let families = "Own,".repeat(20_000);
    for text in [
        sizes(""),
        sizes(r#"transform="rotate(9)""#),
        "<text>S</text>".repeat(10_000),
        format!(
            r#"<g font-family="{families}">{}</g>"#,
            "<text>S</text>".repeat(1_000)
        ),
    ] {
        assert!(refused_soon(&fonts, &with_font(&woff, "", &text)));
    }
    let inner = BASE64.encode(with_font(&woff, "", "<g/>"));
    let uses = r##"<use href="#p"/>"##.repeat(200);
    let svg = format!(
        r#"<svg width="9" height="9"><image id="p" width="9" height="9" href="data:image/svg+xml;base64,{inner}"/>{uses}</svg>"#
    );
    assert!(refused_soon(&fonts, &svg));
}

fn warnings_of_filter(fonts: &Fonts, filter: &str, shape: &str) -> Vec<String> {
    let svg = format!(
        r##"<svg width="60" height="40"><filter id="f">{filter}</filter><path d="M9 9H50V30" fill="none" stroke="red" filter="url(#f)" {shape}/></svg>"##
    );
    let found = render(fonts, svg.as_bytes()).report.warnings;
    let found = found.into_iter().map(|w| w.element);
    found.filter(|e| e.starts_with("svg")).collect()
}

const SHAKE: &str = r#"<feTurbulence type="fractalNoise" baseFrequency=".05" result="a"/><feDisplacementMap in="SourceGraphic" in2="a" scale="5" xChannelSelector="R" yChannelSelector="G"/>"#;

#[test]
fn a_filter_warns_when_a_part_of_its_result_is_not_drawn() {
    let fonts = Fonts::new();
    let elements = |filter: &str| warnings_of_filter(&fonts, filter, "");
    let unread = "<feComponentTransfer result=\"a\"/>";
    for filter in [
        SHAKE.to_string(),
        format!("{unread}<feOffset in=\"SourceGraphic\"/>"),
        format!("{unread}<feOffset in=\"SourceAlpha\"/><feBlend in2=\"b\"/>"),
        "<feBlend mode=\"soft-light\" result=\"SourceAlpha\"/><feOffset/>".to_string(),
    ] {
        assert_eq!(elements(&filter), [""; 0], "{filter}");
    }
    for filter in [
        SHAKE.replace(".05\"", ".05\" seed=\"4\""),
        SHAKE.replace(".05\"", ".05\" numOctaves=\"3\""),
        SHAKE.replace("fractalNoise", "turbulence"),
        SHAKE.replace("\".05\"", "\"-.05\""),
        SHAKE.replace("in2=\"a\"", "in2=\"b\""),
        SHAKE.replace("scale=\"5\"", "scale=\"500\""),
        SHAKE.replace("scale=", "x=\"4\" scale="),
        SHAKE.replace("scale=", "color-interpolation-filters=\"sRGB\" scale="),
        format!("{SHAKE}<feGaussianBlur stdDeviation=\"2\"/>"),
        unread.to_string(),
        format!("{unread}<feOffset/>"),
        format!("{unread}<feOffset in=\"SourceGraphic\"/><feMerge><feMergeNode/><feMergeNode in=\"a\"/></feMerge>"),
        format!("{unread}<feOffset in=\"SourceGraphic\"/><feComposite in2=\"a\" operator=\"in\"/>"),
        "<feOffset in=\"FillPaint\"/>".to_string(),
        "<feBlend mode=\"color-dodge\"/>".to_string(),
        "<feFlood flood-color=\"currentColor\"/>".to_string(),
        "<feOffset dx=\"one\"/>".to_string(),
        "<feOffset width=\"one\"/>".to_string(),
    ] {
        assert_eq!(elements(&filter), ["svg[filter]"], "{filter}");
    }
}

#[test]
fn a_noise_filter_draws_only_upright_and_within_its_limit() {
    let fonts = Fonts::new();
    let turned = warnings_of_filter(&fonts, SHAKE, "transform=\"rotate(20)\"");
    assert_eq!(turned, ["svg[filter]"]);
    let steep = r##"<svg width="800" height="800"><filter id="f"><feGaussianBlur stdDeviation="40"/></filter><rect transform="skewX(89.9)" width="800" height="800" filter="url(#f)"/></svg>"##;
    assert!(!missing(&render(&fonts, steep.as_bytes())));
    let shapes = |count: usize| {
        let shape = r##"<rect width="1000" height="1000" filter="url(#f)"/>"##.repeat(count);
        format!(r#"<svg width="1000" height="1000"><filter id="f">{SHAKE}</filter>{shape}</svg>"#)
    };
    assert!(!missing(&render(&fonts, shapes(1).as_bytes())));
    assert!(missing(&render(&fonts, shapes(6).as_bytes())));
}

#[test]
fn shadows_and_other_filter_chains_are_those_of_chromium() {
    off_from_chromium("shadows", |name, _, _, off| {
        let far = off.iter().filter(|off| **off > 2).count();
        assert!(far <= 12, "{name}: {far} px over 2 levels");
    });
}

#[test]
fn long_filter_chains_end_soon() {
    let fonts = Fonts::new();
    for (count, step) in [
        (60, r#"<feColorMatrix type="hueRotate" values="9"/>"#),
        (4_000, r#"<feMorphology operator="dilate" radius="256"/>"#),
        (
            4_000,
            r#"<feComposite in2="SourceGraphic" operator="arithmetic" k1=".5" k2=".5"/>"#,
        ),
        (4_000, r#"<feDropShadow dx="1.5" dy="1.5"/>"#),
        (
            4_000,
            r#"<feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge>"#,
        ),
    ] {
        let steps = step.repeat(count);
        let svg = format!(
            r##"<svg width="800" height="800"><filter id="f">{steps}</filter><circle cx="400" cy="400" r="300" fill="red" filter="url(#f)"/></svg>"##
        );
        assert!(missing(&render(&fonts, svg.as_bytes())), "{step}");
    }
}

#[test]
fn noise_moves_pixels_in_from_beyond_the_edge_of_the_svg() {
    let fonts = Fonts::new();
    let draw = |attrs: &str| {
        let shape =
            format!(r##"<rect x="-30" y="-30" width="120" height="120" fill="red" {attrs}/>"##);
        let noise = r#"<feTurbulence type="fractalNoise" baseFrequency=".05" result="a"/><feDisplacementMap in="SourceGraphic" in2="a" scale="20" xChannelSelector="R" yChannelSelector="G"/>"#;
        let svg =
            format!(r#"<svg width="60" height="60"><filter id="f">{noise}</filter>{shape}</svg>"#);
        image(&fonts, svg.as_bytes()).unwrap()
    };
    assert!(draw(r#"filter="url(#f)""#) == draw(""));
}

#[test]
fn faint_blurs_round_like_those_of_chromium() {
    off_from_chromium("faint-blurs", |name, _, _, off| {
        let most = off.iter().max().unwrap();
        let far = off.iter().filter(|off| **off > 0).count();
        assert!(*most <= 1 && far <= 100, "{name}: {far} px, {most} levels");
    });
}

#[test]
fn the_edges_of_a_blurred_shape_have_the_colors_of_chromium() {
    off_from_chromium("dark-edges", |name, _, _, off| {
        let far = off.iter().filter(|off| **off > 3).count();
        assert!(far <= 2, "{name}: {far} px over 3 levels");
    });
}

#[test]
fn a_blur_of_zero_leaves_a_shape_as_it_is() {
    let fonts = Fonts::new();
    let draw = |attrs: &str| {
        let filter = r#"<filter id="f"><feGaussianBlur stdDeviation="0"/></filter>"#;
        let shape = r##"<path d="M9.3 8.6H40V30H9.3z" fill="#092169" ATTRS/>"##;
        let shape = shape.replace("ATTRS", attrs);
        let svg = format!(r#"<svg width="60" height="40">{filter}{shape}</svg>"#);
        image(&fonts, svg.as_bytes()).unwrap()
    };
    assert!(draw(r#"filter="url(#f)""#) == draw(""));
}

#[test]
fn a_blur_mixes_colors_in_the_space_of_chromium() {
    let fonts = Fonts::new();
    let linear = [213, 208, 201, 192, 183, 172, 159, 146, 132, 117, 101, 86];
    let srgb = [202, 192, 179, 165, 149, 132, 115, 98, 82, 68, 55, 45];
    let draw = |before: &str, root: &str, filter: &str, steps: &str, part: &str| {
        let svg = format!(
            r##"<svg width="200" height="100" {root}>{before}<g><filter id="f" {filter}>{steps}<feGaussianBlur stdDeviation="5" {part}/></filter></g><rect width="200" height="100" fill="white"/><g filter="url(#f)"><rect x="20" y="20" width="80" height="50" fill="#e11d48"/><rect x="100" y="20" width="80" height="50" fill="#16a34a"/></g></svg>"##
        );
        let (w, _, px) = shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).unwrap();
        let row: [u8; 12] = std::array::from_fn(|i| px[(45 * w as usize + 94 + i) * 4]);
        row
    };
    let attr = |value: &str| format!(r#"color-interpolation-filters="{value}""#);
    let style = |value: &str| format!(r#"style="color-interpolation-filters: {value}""#);
    let rule = "<style>feGaussianBlur{color-interpolation-filters:sRGB}</style>";
    let (s, l) = (attr("sRGB"), attr("linearRGB"));
    for (before, root, filter, part, want) in [
        ("", "", "", "", linear),
        ("", "", &*s, "", srgb),
        ("", "", "", &*s, srgb),
        ("", &*s, "", "", srgb),
        ("", "", &*s, &*l, linear),
        ("", "", &*s, &*attr("inherit"), srgb),
        ("", "", &*s, &*attr("rgb"), srgb),
        ("", "", "", &*attr("SRGB"), srgb),
        ("", "", "", &*attr("auto"), srgb),
        ("", "", &*s, &*style("initial"), linear),
        ("", "", &*l, &*style("sRGB"), srgb),
        (rule, "", "", &*l, srgb),
    ] {
        assert_eq!(
            draw(before, root, filter, "", part),
            want,
            "{before} {root} {filter} {part}"
        );
    }
    let steps = format!(r#"<feFlood flood-opacity="0" {s}/><feBlend in="SourceGraphic" {s}/>"#);
    assert_eq!(draw("", "", "", &steps, ""), linear);
}

#[test]
fn a_wide_blur_leaves_the_middle_of_a_large_shape_as_it_is() {
    let fonts = Fonts::new();
    for deviation in [40, 135, 137, 180, 400] {
        let svg = format!(
            r##"<svg width="60" height="60"><filter id="f" filterUnits="userSpaceOnUse" x="-2000" y="-2000" width="4060" height="4060"><feGaussianBlur stdDeviation="{deviation}"/></filter><rect x="-2000" y="-2000" width="4060" height="4060" filter="url(#f)"/></svg>"##
        );
        let (_, _, px) = shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).unwrap();
        let middle = &px[(30 * 60 + 30) * 4..][..4];
        assert_eq!(middle, [0, 0, 0, 255], "{deviation}");
    }
}

#[test]
fn a_blur_has_the_pixels_of_chromium() {
    let fonts = Fonts::new();
    for (deviation, row, column) in [
        (
            "0.6",
            [225, 225, 225, 225, 225, 225, 22, 22, 22, 22, 22, 22],
            [255, 255, 255, 255, 255, 255, 29, 29, 29, 29, 29, 29],
        ),
        (
            "1",
            [225, 225, 225, 225, 208, 157, 90, 39, 22, 22, 22, 22],
            [255, 255, 255, 255, 236, 180, 104, 48, 29, 29, 29, 29],
        ),
        (
            "3",
            [217, 209, 197, 180, 159, 136, 111, 88, 67, 50, 38, 30],
            [255, 237, 224, 204, 181, 156, 128, 103, 80, 60, 47, 38],
        ),
        (
            "8 1",
            [176, 167, 158, 149, 139, 129, 118, 108, 98, 89, 80, 71],
            [255, 255, 255, 255, 236, 180, 104, 48, 29, 29, 29, 29],
        ),
        (
            "40",
            [199, 198, 197, 196, 195, 195, 194, 193, 192, 191, 190, 189],
            [255, 193, 192, 191, 190, 189, 189, 188, 187, 186, 185, 185],
        ),
    ] {
        let svg = format!(
            r##"<svg width="200" height="100"><filter id="f" color-interpolation-filters="sRGB"><feGaussianBlur stdDeviation="{deviation}"/></filter><rect width="200" height="100" fill="white"/><g filter="url(#f)"><rect x="20" y="20" width="80" height="50" fill="#e11d48"/><rect x="100" y="20" width="80" height="50" fill="#16a34a"/></g></svg>"##
        );
        let (w, _, px) = shot(&fonts, svg.as_bytes(), 1.0, Theme::Light).unwrap();
        let at = |x: usize, y: usize, channel: usize| px[(y * w as usize + x) * 4 + channel];
        let own: [u8; 12] = std::array::from_fn(|i| at(94 + i, 45, 0));
        assert_eq!(own, row, "row at {deviation}");
        let own: [u8; 12] = std::array::from_fn(|i| at(50, 14 + i, 1));
        assert_eq!(own, column, "column at {deviation}");
    }
    let strips = |count: usize| {
        let strip = r##"<rect width="1" height="1000" filter="url(#f)"/>"##.repeat(count);
        format!(
            r#"<svg width="1" height="1000"><filter id="f"><feGaussianBlur stdDeviation="9e9 0"/></filter>{strip}</svg>"#
        )
    };
    assert!(!missing(&render(&fonts, strips(9).as_bytes())));
    assert!(missing(&render(&fonts, strips(200).as_bytes())));
}

#[test]
fn the_stroke_of_stretched_text_is_as_wide_as_its_letters() {
    let fonts = Fonts::new();
    let draw = |length: u32, scale: u32| {
        let svg = format!(
            r#"<svg width="120" height="40"><g transform="scale({scale} 1)"><text y="30" text-rendering="geometricPrecision" fill="none" stroke="red" stroke-width="2" lengthAdjust="spacingAndGlyphs" textLength="{length}">Star</text></g></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    assert!(draw(100, 1) == draw(50, 2));
}

#[test]
fn stretched_text_clips_in_its_width_and_warns_when_it_has_two_parts() {
    let fonts = Fonts::new();
    let svg = |text: &str, length: &str| {
        format!(
            r##"<svg width="120" height="40"><clipPath id="c"><text y="30" lengthAdjust="spacingAndGlyphs" {length}>{text}</text></clipPath><rect width="120" height="40" clip-path="url(#c)"/></svg>"##
        )
    };
    let draw = |length: &str| image(&fonts, svg("Star", length).as_bytes()).unwrap();
    assert!(draw(r#"textLength="0""#) == draw(""));
    let gaps = svg("Star", r#"textLength="0""#).replace("AndGlyphs", "");
    assert!(image(&fonts, gaps.as_bytes()).unwrap() == draw(""));
    assert!(draw(r#"textLength="100""#) != draw(""));
    let lost = |text: &str| -> Vec<String> {
        let svg = svg(text, r#"textLength="100""#);
        let found = render(&fonts, svg.as_bytes()).report.warnings;
        let found = found.into_iter().map(|w| w.element);
        found.filter(|e| e.starts_with("svg")).collect()
    };
    assert_eq!(lost("Star"), [""; 0]);
    assert_eq!(lost(r#"St<tspan x="60">ar</tspan>"#), ["svg[lengthAdjust]"]);
}

#[test]
fn an_svg_without_a_view_box_is_drawn_at_its_own_scale_on_a_side_without_a_size() {
    let fonts = Fonts::new();
    let circle = r#"<circle cx="50" cy="40" r="30" fill="red"/>"#;
    let draw = |root: &str, attrs: &str| {
        let svg = format!("<svg {root}>{circle}</svg>");
        sized(&fonts, svg.as_bytes(), attrs, 1.0, Theme::Light).unwrap()
    };
    for (root, attrs, same) in [
        ("", r#"width="200""#, r#"width="200" height="150""#),
        (
            r#"width="100""#,
            r#"height="75""#,
            r#"width="100" height="75""#,
        ),
        (
            r#"height="50""#,
            r#"width="600""#,
            r#"width="600" height="50""#,
        ),
        (
            r#"width="100%" height="100%""#,
            r#"width="200""#,
            r#"width="200" height="150""#,
        ),
    ] {
        assert!(draw(root, attrs) == draw(same, ""), "{root} {attrs}");
    }
}

#[test]
fn an_inner_svg_has_the_scale_of_its_own_sides_as_in_chromium() {
    let fonts = Fonts::new();
    let draw = |root: &str| {
        let inner = format!(
            "%3Csvg xmlns='http://www.w3.org/2000/svg' {root}>%3Crect width='9' height='9' fill='red'/>%3C/svg>"
        );
        let svg = format!(
            r#"<svg width="60" height="60"><image width="40" height="50" href="data:image/svg+xml,{inner}"/></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    let own = draw("");
    assert!(draw("width='20' height='25'") != own);
    let lone = "width='20' preserveAspectRatio='none'";
    assert!(draw(lone) == draw("width='20'") && draw(lone) != own);
    for root in [
        "width='0' height='25'",
        "width='20' height='0'",
        "width='0'",
    ] {
        assert!(draw(root) == own, "{root}");
    }
    for (percent, units) in [
        ("width='50%25'", "width='20'"),
        ("height='40%25'", "height='20'"),
        ("width='200%25' height='25'", "width='80' height='25'"),
        ("width='100%25' height='100%25'", ""),
        ("width='0%25' height='25'", ""),
        ("width='-50%25'", ""),
        ("width='50%25' viewBox='0 0 9 9'", "viewBox='0 0 9 9'"),
    ] {
        assert!(draw(percent) == draw(units), "{percent}");
    }
}

#[test]
fn svg_intrinsic_sizes_match_chromium() {
    let fonts = all_fonts();
    let rect = "<rect width=\"50\" height=\"20\" fill=\"red\"/>";
    for (root, attrs, size) in [
        ("width=\"100\"", "width=\"200\"", (200.0, 150.0)),
        ("height=\"40\"", "height=\"80\"", (300.0, 80.0)),
        ("", "width=\"200\"", (200.0, 150.0)),
        (
            "viewBox=\"0 0 100 40\" preserveAspectRatio=\"none\"",
            "",
            (300.0, 150.0),
        ),
        (
            "width=\"100\" preserveAspectRatio=\"none\"",
            "",
            (300.0, 150.0),
        ),
        (
            "height=\"80\" viewBox=\"0 0 100 40\" preserveAspectRatio=\"none\"",
            "",
            (300.0, 150.0),
        ),
        (
            "width=\"100\" height=\"80\" preserveAspectRatio=\"none\"",
            "",
            (100.0, 80.0),
        ),
        ("width=\"50%\" height=\"40\"", "", (300.0, 40.0)),
        ("viewBox=\"0 0 100 40\"", "", (800.0, 320.0)),
        (
            "width=\"100\" height=\"40\"",
            "width=\"200\"",
            (200.0, 80.0),
        ),
    ] {
        let svg = format!(
            r#"<?xml version="1.0"?><!-- > --><svg xmlns="http://www.w3.org/2000/svg" aria-label="x > y" data-title='a > b' {root}>{rect}</svg>"#
        );
        for dpr in [1.0, 2.0] {
            for theme in [Theme::Light, Theme::Dark] {
                let out = rendered(&fonts, svg.as_bytes(), attrs, dpr, theme);
                let r = drawn(&out).unwrap_or_else(|| panic!("{root} {attrs}: not drawn"));
                assert_eq!((r.w, r.h), size, "{root} {attrs} {dpr} {theme:?}");
            }
        }
    }
}

#[test]
fn svg_height_rounds_after_scaling_the_view_box() {
    let fonts = Fonts::new();
    for (size, expected) in [("336 315", 303.75), ("1331 311", 75.703125)] {
        let svg = format!("<svg viewBox='0 0 {size}'/>");
        let out = rendered(&fonts, svg.as_bytes(), "width='324'", 2.0, Theme::Light);
        assert_eq!(out.geometry.images[0].h, expected, "{size}");
    }
}

#[test]
fn an_svg_fill_needs_room_for_the_coverage_mask() {
    let fonts = all_fonts();
    let svg = br#"<svg width="100" height="100"><rect width="100" height="100"/></svg>"#;
    let url = "https://camo.githubusercontent.com/fill";
    let html = format!(r#"<p dir="auto"><img src="{url}" alt="fill"></p>"#);
    let mut opts = Options {
        media: Media::new([(url.to_string(), Fetched::Loaded(svg_file(svg)))]),
        ..Options::new(800.0, Theme::Light)
    };
    let pixels = 200 * 200;
    opts.limits.max_decoded_bytes = 4 * pixels;
    let out = render_markdown(&fonts, &html, &opts).unwrap();
    assert!(missing(&out) && drawn(&out).is_none());
    opts.limits.max_decoded_bytes = 6 * pixels;
    let out = render_markdown(&fonts, &html, &opts).unwrap();
    assert!(drawn(&out).is_some());
}

#[test]
fn a_ratio_only_svg_fills_its_table_cell_like_chromium() {
    let fonts = all_fonts();
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 40"><rect width="100" height="40" fill="red"/></svg>"#;
    let url = "https://camo.githubusercontent.com/review";
    let head = "<thead><tr><th>Build result</th><th>Status</th></tr></thead>";
    let table = |header: &str| {
        format!(
            r#"<table>{header}<tbody><tr><td><picture><img src="{url}" alt="badge" style="max-width: 100%;"></picture></td><td>passing</td></tr></tbody></table>"#
        )
    };
    let opts = Options {
        dpr: 2.0,
        media: Media::new([(url.to_string(), Fetched::Loaded(svg_file(svg)))]),
        ..Options::new(390.0, Theme::Light)
    };
    for (header, size) in [(head, (80.46875, 32.1875)), ("", (0.0, 0.0))] {
        let out = render_markdown(&fonts, &table(header), &opts).unwrap();
        assert!(!missing(&out), "{header}: {:?}", out.report.warnings);
        let r = out.geometry.images[0];
        assert_eq!((r.w, r.h), size, "{header}");
        let drawn = out.list.items.iter().find_map(|i| match i {
            Item::Image { rect, bitmap, .. } => Some((
                ((rect.w * 2.0).round() as u32, (rect.h * 2.0).round() as u32),
                (bitmap.width, bitmap.height),
            )),
            _ => None,
        });
        let (box_px, bitmap_px) = drawn.unwrap_or_default();
        assert_eq!(bitmap_px, box_px, "{header}");
    }
    let mut tight = opts.clone();
    tight.limits.max_media_work = 4096;
    let out = render_markdown(&fonts, &table(head), &tight).unwrap();
    assert!(missing(&out), "{:?}", out.report.warnings);
}

#[test]
fn a_ratio_only_svg_picture_floors_its_height_like_chromium() {
    let fonts = all_fonts();
    let url = "https://camo.githubusercontent.com/standalone";
    let html = format!(
        r#"<p dir="auto"><themed-picture data-catalyst-inline="true"><picture><img alt="badge" src="{url}"></picture></themed-picture></p>"#
    );
    for (view_box, size) in [
        ("0 0 100 40", (390.96875, 156.390625)),
        ("0 0 1000 1", (390.625, 0.390625)),
    ] {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view_box}"><rect width="100" height="40" fill="red"/></svg>"#
        );
        let opts = Options {
            dpr: 2.0,
            media: Media::new([(url.to_string(), Fetched::Loaded(svg_file(svg.as_bytes())))]),
            ..Options::new(391.0, Theme::Light)
        };
        let out = render_markdown(&fonts, &html, &opts).unwrap();
        assert!(!missing(&out), "{view_box}: {:?}", out.report.warnings);
        let r = out.geometry.images[0];
        assert_eq!((f64::from(r.w), f64::from(r.h)), size, "{view_box}");
    }
}

#[test]
fn the_sides_of_an_image_are_as_long_as_in_chromium() {
    let fonts = all_fonts();
    let url = "https://camo.githubusercontent.com/sides";
    for (svg, img, size) in [
        (
            r#"width="800" height="533.333""#,
            "",
            (799.984375, 533.328125),
        ),
        (r#"width="800" height="533.25""#, "", (800.0, 533.25)),
        (r#"width="479.7""#, "", (479.703125, 150.0)),
        (r#"height="194.6""#, "", (300.0, 194.59375)),
        (
            r#"height="35" viewBox="0 0 880 412.1""#,
            "",
            (74.703125, 34.984375),
        ),
        (
            r#"width="567" viewBox="0 0 374 29""#,
            "",
            (566.84375, 43.953125),
        ),
        (r#"viewBox="0 0 148 39""#, "", (799.9375, 210.796875)),
        (r#"width="913" height="234""#, "", (799.96875, 205.03125)),
        (
            r#"viewBox="0 0 750 383""#,
            r#"height="56.92""#,
            (111.421875, 56.90625),
        ),
        (r#"width="153""#, r#"height="70.98""#, (153.0, 70.96875)),
        (r#"height="53""#, r#"width="117.752""#, (117.75, 53.0)),
        (r#"height="375.151""#, r#"width="33%""#, (264.0, 375.15625)),
        (r#"width="10ch" height="60""#, "", (91.484375, 59.984375)),
        (
            r#"width="10rem" height="60" font-size="12""#,
            "",
            (120.0, 60.0),
        ),
        (
            r#"width="10lh" height="60" style="font-size:12px""#,
            "",
            (170.0, 60.0),
        ),
        (r#"width="calc(50% + 20px)" height="60""#, "", (30.0, 60.0)),
        (
            r#"width="calc(50%)" height="60" viewBox="0 0 40 20""#,
            "",
            (120.0, 60.0),
        ),
    ] {
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {svg}/>"#);
        let html = format!(r#"<p><img src="{url}" {img} style="max-width: 100%;"></p>"#);
        let opts = Options {
            media: Media::new([(url.to_string(), Fetched::Loaded(svg_file(svg.as_bytes())))]),
            ..Options::new(800.0, Theme::Light)
        };
        let r = render_markdown(&fonts, &html, &opts)
            .unwrap()
            .geometry
            .images[0];
        assert_eq!((f64::from(r.w), f64::from(r.h)), size, "{svg} {img}");
    }
}

#[test]
fn a_mark_has_the_face_of_the_letters_in_its_run_in_an_svg() {
    let fonts = all_fonts();
    for (text, joins) in [
        ("عربي \u{64b}عربي", true),
        ("1\u{20dd}<tspan fill='red'>漢</tspan>", true),
        ("1\u{20dd}<tspan x='70'>漢</tspan>", false),
        ("1\u{20dd}<tspan font-size='20'>漢</tspan>", false),
    ] {
        let draw = |family: &str| {
            let svg = format!(
                r#"<svg width="120" height="40"><text x="60" y="25" text-anchor="middle" font-family="{family}">{text}</text></svg>"#
            );
            image(&fonts, svg.as_bytes()).unwrap()
        };
        let named = draw("Noto Sans, Noto Sans Arabic, Noto Sans CJK JP");
        assert_eq!(draw("Noto Sans") == named, joins, "{text:?}");
    }
}

#[test]
fn full_width_punctuation_closes_up_across_elements_of_an_svg_text() {
    let fonts = all_fonts();
    let draw = |text: &str| {
        let svg = format!(
            r#"<svg width="120" height="40"><text x="10" y="25" font-size="16">{text}</text></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    for (text, placed) in [
        (
            "测））测",
            "测）<tspan x='34'>）</tspan><tspan x='50'>测</tspan>",
        ),
        ("测）·", "测）<tspan x='34'>·</tspan>"),
        ("测）<tspan>）</tspan>", "测）<tspan x='34'>）</tspan>"),
        (
            "测）<tspan dx='5'>）</tspan>",
            "测）<tspan x='39'>）</tspan>",
        ),
        ("测（（", "测（<tspan x='34'>（</tspan>"),
    ] {
        assert!(draw(text) == draw(placed), "{text}");
    }
    assert!(draw("测）<tspan y='25'>）</tspan>") == draw("测）<tspan x='42'>）</tspan>"));
    let simplified = |text: &str| {
        draw(&format!(
            r#"<tspan font-family="Noto Sans CJK SC">{text}</tspan>"#
        ))
    };
    assert!(simplified("测：）") == simplified("测：<tspan x='34'>）</tspan>"));
}

#[test]
fn a_named_cjk_font_in_an_svg_has_its_letters_and_warns_in_bold() {
    let fonts = all_fonts();
    let shown = |name: &str, weight: u16, text: &str| {
        let text = format!(
            r#"<text y="15" font-family="'{name}', 'Noto Sans'" font-weight="{weight}">{text}</text>"#
        );
        unread(&fonts, &text)
    };
    let sc = "Noto Sans CJK SC";
    let warning = ["svg[font-weight]"];
    assert_eq!(shown(sc, 700, "Ab").0, warning);
    assert_eq!(shown(sc, 700, "漢").0, warning);
    assert_eq!(shown(sc, 501, "漢").0, warning);
    assert_eq!(shown(sc, 500, "漢").0, [""; 0]);
    assert_eq!(shown(sc, 700, "عربي").0, [""; 0]);
    assert_eq!(shown("Noto Sans", 700, "漢").0, [""; 0]);
    assert!(shown(sc, 700, "Ab").1 != shown(sc, 400, "Ab").1);
    assert!(shown(sc, 400, "Ab").1 != shown("Noto Sans", 400, "Ab").1);
    assert!(shown(sc, 400, "直").1 != shown("Noto Sans CJK JP", 400, "直").1);
}

#[test]
fn bold_fallback_text_counts_toward_the_work_limit() {
    let fonts = all_fonts();
    let badge = |n: usize| {
        let text = "漢".repeat(n);
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><g transform="scale(0.003)"><text y="100000" font-weight="700" font-size="100000">{text}</text></g></svg>"#
        )
    };
    assert!(image(&fonts, badge(4).as_bytes()).is_some());
    assert!(image(&fonts, badge(70_000).as_bytes()).is_none());
}

#[test]
fn a_shape_with_one_paint_fades_like_its_color() {
    let fonts = Fonts::new();
    let draw = |shape: &str| {
        let svg = format!(
            r##"<svg width="60" height="40"><linearGradient id="g"><stop stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient><mask id="m"><circle cx="30" cy="20" r="15" fill="white"/></mask><filter id="b"><feGaussianBlur stdDeviation="2"/></filter>{shape}</svg>"##
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    for shape in [
        r#"<circle cx="30" cy="20" r="15.5" fill="teal""#,
        r#"<path d="M5 5L55 35L5 30z" fill="url(#g)""#,
        r#"<path d="M5 5L55 35L5 30" fill="none" stroke="teal" stroke-width="5""#,
        r#"<path d="M5 5L55 35L5 30" fill="none" stroke="teal" stroke-width=".4""#,
    ] {
        let faded = draw(&format!(r#"{shape} opacity=".3"/>"#));
        let paint = draw(&format!(
            r#"{shape} fill-opacity=".3" stroke-opacity=".3"/>"#
        ));
        assert!(faded == paint, "{shape}");
        assert!(faded != draw(&format!("{shape}/>")), "{shape}");
    }
    for shape in [
        r#"<rect x="9" y="9" width="40" height="20" fill="teal" stroke="red" stroke-width="6""#,
        r#"<circle cx="25" cy="15" r="15.5" fill="teal" mask="url(#m)""#,
        r#"<circle cx="30" cy="20" r="9.5" fill="teal" filter="url(#b)""#,
    ] {
        let faded = draw(&format!(r#"{shape} opacity=".3"/>"#));
        let group = draw(&format!(r#"<g opacity=".3">{shape}/></g>"#));
        assert!(faded == group, "{shape}");
    }
}

#[test]
fn a_large_svg_with_hundreds_of_faded_shapes_is_drawn() {
    let dots: String = (0..400)
        .map(|i| {
            let (x, y) = (25 + i % 20 * 50, 25 + i / 20 * 50);
            format!(r#"<circle cx="{x}" cy="{y}" r="9" opacity=".5"/>"#)
        })
        .collect();
    let svg = format!(r#"<svg width="800" viewBox="0 0 1000 1000">{dots}</svg>"#);
    let out = render(&Fonts::new(), svg.as_bytes());
    assert!(!missing(&out), "{:?}", out.report.warnings);
}

#[test]
fn shapes_of_a_clip_are_joined_as_in_chromium() {
    every_channel_is_within(2, "joined-shapes");
}

#[test]
fn a_shape_with_no_box_in_its_clip_is_absent_as_in_chromium() {
    every_channel_is_within(4, "empty-clips");
}

#[test]
fn each_shape_of_a_faded_inner_svg_is_cut_as_in_chromium() {
    every_channel_is_within(3, "faded-svg");
}

#[test]
fn an_svg_image_with_a_background_has_the_edges_of_chromium() {
    every_channel_is_within(3, "image-grounds");
}

#[test]
fn an_svg_image_ends_at_whole_units_as_in_chromium() {
    every_channel_is_within(4, "image-cuts");
}

#[test]
fn a_turned_svg_image_far_beyond_the_page_covers_it() {
    let inner = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='10' height='10'%3E%3Cpath d='M0 0h10v10H0z' fill='%2300f'/%3E%3C/svg%3E";
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><g transform="translate(20 20) rotate(10) scale(1e15)"><image x="-5" y="-5" width="10" height="10" href="{inner}"/></g></svg>"#
    );
    let (_, _, px) = image(&Fonts::new(), svg.as_bytes()).unwrap();
    assert!(px.as_chunks().0.iter().all(|p| *p == [0, 0, 255, 255]));
}

#[test]
fn nested_clips_are_one_only_with_nothing_drawn_between_as_in_chromium() {
    every_channel_is_within(4, "clips-between");
}

#[test]
fn texts_in_an_svg_image_are_those_of_chromium() {
    every_channel_is_within(4, "image-texts");
}

#[test]
fn texts_under_two_scales_have_the_size_of_chromium() {
    every_channel_is_within(4, "double-scales");
}

#[test]
fn curves_cut_at_a_clip_are_those_of_chromium() {
    every_channel_is_within(8, "cut-curves");
}

#[test]
fn a_paint_from_outside_the_svg_is_its_fallback_as_in_chromium() {
    every_channel_is_within(4, "far-paints");
}

#[test]
fn a_shape_with_a_fallback_is_a_part_of_its_faded_group() {
    let fonts = Fonts::new();
    let draw = |fill: &str| {
        let svg = format!(
            r#"<svg width="60" height="40"><g opacity=".3"><path d="M5 5h9v9H5z"/><path d="M9 9h9v9H9z"/><path d="M40 20h9v9h-9z" fill="{fill}"/></g></svg>"#
        );
        image(&fonts, svg.as_bytes()).unwrap()
    };
    assert!(draw("url(#gone) teal") == draw("teal"));
    assert!(draw("url(#gone) teal") != draw("none"));
}

#[test]
fn gradients_have_the_dither_pattern_of_chromium() {
    off_from_chromium("gradient-dither", |name, _, _, off| {
        let differ = off.iter().filter(|off| **off > 0).count();
        assert!(differ * 3000 <= off.len(), "{name}: {differ} px");
        assert!(off.iter().all(|off| *off <= 1), "{name}");
    });
}

#[test]
fn rules_and_declarations_end_where_they_do_in_chromium() {
    every_channel_is_within(2, "rule-ends");
}

#[test]
fn rules_in_rules_have_the_elements_of_chromium() {
    every_channel_is_within(0, "nested-rules");
}

#[test]
fn a_rule_with_an_invalid_selector_has_no_effect_as_in_chromium() {
    every_channel_is_within(0, "selector-lists");
}

#[test]
fn rules_in_rules_count_toward_the_work_limit() {
    let fonts = all_fonts();
    let is_drawn = |inner: &str, count: usize| {
        let (list, inner) = ("g,".repeat(count), inner.repeat(count));
        let svg = format!(
            r#"<svg width="9" height="9"><style>{list}g{{{inner}}}</style><path d="M0 0h9v9H0z"/></svg>"#
        );
        image(&fonts, svg.as_bytes()).is_some()
    };
    for inner in ["a{}fill:red;", "a{fill:red}"] {
        assert!(is_drawn(inner, 20));
        assert!(!is_drawn(inner, 3_000));
    }
}

#[test]
fn chains_of_clips_are_scaled_by_the_exact_box_as_in_chromium() {
    every_channel_is_within(2, "box-widths");
}

#[test]
fn units_of_a_flat_box_and_of_a_blur_are_those_of_chromium() {
    every_channel_is_within(2, "box-units");
}

#[test]
fn attributes_end_where_they_do_in_chromium() {
    every_channel_is_within(4, "attribute-ends");
}
