use sosie_core::github::{Report, Warning, WarningCode};
use sosie_resolve::draw::{findings, Source};
use sosie_resolve::Resolved;

fn report(warnings: Vec<Warning>) -> Report {
    Report {
        width: 800.0,
        height: 100.0,
        warnings,
        clipped_lines: 0,
    }
}

#[test]
fn a_warning_of_one_theme_is_reported_once_beside_the_stored_notes() {
    let resolved = Resolved::parse(
        br#"{"kind":"markdown","body":{"html":"<p>x</p>","origin":"markdown-endpoint"},
            "resolve":{"calls":1,"ms":0,"context":"o/r","origin":"markdown-endpoint",
            "warnings":[{"code":"write-unverified","element":"review"}]}}"#,
    )
    .unwrap();
    let lost = Warning {
        code: WarningCode::UnknownElement,
        element: "span.pl-zz".to_string(),
    };
    for (light, dark) in [
        (vec![], vec![lost.clone()]),
        (vec![lost.clone()], vec![]),
        (vec![lost.clone()], vec![lost.clone()]),
    ] {
        let found = findings(&resolved, [&report(light), &report(dark)]);
        let shown: Vec<_> = found
            .iter()
            .map(|f| (f.code, f.element.as_str(), f.origin))
            .collect();
        assert_eq!(
            shown,
            [
                (WarningCode::UnknownElement, "span.pl-zz", Source::Render),
                (WarningCode::WriteUnverified, "review", Source::Resolve),
            ]
        );
    }
}
