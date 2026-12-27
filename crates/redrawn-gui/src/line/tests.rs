use super::svg::{OFFERED, Useless, load, read_text, template};
use super::*;
use redrawn_config::look::Corner;
use std::path::Path;

fn corner(line: &Line) -> Vec<[f32; 2]> {
    let look = look_of(Leaf::of("corner"), &line.value()).expect("redrawn takes it");
    match &look.corner[0] {
        Corner::Drawn(points) => points.to_vec(),
        other => panic!("{other:?}"),
    }
}

/// How far the farthest point of one line is from the other one.
fn apart(a: &Line, points: &[[f32; 2]]) -> f64 {
    let far = |p: &[f32; 2]| a.nearest(p.map(f64::from)).0;
    points.iter().map(far).fold(0., f64::max)
}

fn read(value: impl Into<String>) -> Line {
    Line::read(Kind::Corner, &Value::text(value)).unwrap()
}

/// As redrawn has it, in its `corner.rs`.
fn superellipse(n: f64) -> Vec<[f32; 2]> {
    let at = |i: usize| {
        let (sin, cos) = (i as f64 / 64. * std::f64::consts::FRAC_PI_2).sin_cos();
        let at = match n < 1. {
            true => [sin, cos].map(|v| v.powf(2. * n)),
            false => [cos, sin].map(|v| 1. - v.powf(2. / n)),
        };
        at.map(|v| v as f32)
    };
    (0..=64).map(at).collect()
}

#[test]
fn begins_with_the_shape_that_is_set() {
    for n in [0.05, 0.3, 0.5, 0.9, 1., 1.5, 2., 2.618, 4., 8., 20.] {
        let line = Line::superellipse(n);
        let off = apart(&line, &superellipse(n));
        assert!(off < 0.012, "{n}: {off}");
        assert!(line.is_good() && line.is_symmetrical(), "{n}: {line:?}");
        let read = corner(&line);
        let ends = (read[0], *read.last().unwrap());
        assert_eq!(ends, ([0., 1.], [1., 0.]), "{n}: {line:?}");
    }
    for name in ["round", "squircle", "square", "bevel", "scoop", "notch"] {
        assert!(read(name).is_good(), "{name}");
    }
    let square = Line::superellipse(f64::INFINITY);
    assert_eq!(square.value(), Value::text("M0,1 L0,0 L1,0"));
    assert_eq!(read("round").points.len(), 2);
    assert_eq!(read("squircle").points.len(), 3);
}

#[test]
fn a_path_becomes_points_and_the_same_path_again() {
    for path in [
        "M0,1 C0,0.448 0.448,0 1,0",
        "M0,20 L4,10 40,0",
        "M147,-100 l-36,10 l-4,10",
        "M0,8 Q0,0 8,0",
        "M0,8 A8,8 0 0 1 8,0",
        "m0,8a8 8 0 018-8",
        "M0,8 H3 V5 S6,3 8,0",
        "M0,4 L-1,3 1,2 4,-2 2,0",
    ] {
        let line = read(path);
        let look = look_of(Leaf::of("corner"), &Value::text(path)).unwrap();
        let Corner::Drawn(points) = &look.corner[0] else {
            panic!()
        };
        // What is outside of the window is cut off by redrawn.
        let inside = points.iter().copied().filter(|p| p[0] > 0. && p[1] > 0.);
        let inside: Vec<_> = inside.collect();
        assert!(apart(&line, &inside) < 0.002, "{path}");
        assert!(line.is_good(), "{path}");
        let again = read(match line.value() {
            Value::Text(text) => text,
            _ => panic!(),
        });
        assert_eq!(again.value(), line.value());
    }
}

#[test]
fn curves_have_two_handles_or_more_points() {
    let read = |value: Value| Line::read(Kind::Motion, &value).unwrap();
    let four = |all: [f64; 4]| Value::List(all.map(Value::Number).into());
    let smooth = read(Value::text("smooth"));
    assert_eq!(smooth.value(), four([0.17, 0., 0.11, 1.]));
    let own = four([0.3, -0.2, 0.5, 1.4]);
    assert_eq!(read(own.clone()).value(), own);
    let bounce = read(Value::text("bounce"));
    assert_eq!(bounce.points.len(), 5);
    let look = look_of(Leaf::of("curve"), &bounce.value()).unwrap();
    let wanted = Curve::named("bounce").unwrap();
    for i in 0..=50 {
        let t = i as f32 / 50.;
        let off = look.open.curve.at(t) - wanted.at(t);
        assert!(off.abs() < 0.01, "{t}: {off}");
    }
    assert_eq!(Line::read(Kind::Motion, &Value::text("spring")), None);
    // In a picture, up is what becomes less.
    let drawn = read(Value::text("M0,100 C30,100 0,0 100,0"));
    assert_eq!(drawn.value(), four([0.3, 0., 0., 1.]));
}

#[test]
fn both_halves_move_together() {
    let mut line = read("squircle");
    line.drag(Part::After(0), [0.1, 0.3], true);
    let other = line.points[2].before;
    assert!(length(minus(other, [0.3, 0.1])) < 1e-9);
    assert!(line.is_symmetrical());
    // The point on the diagonal stays there, and its handles across it.
    line.drag(Part::Point(1), [0.3, 0.2], true);
    assert_eq!(line.points[1].at, [0.25, 0.25]);
    line.drag(Part::After(1), [0.5, 0.2], true);
    let Point { before, after, .. } = line.points[1];
    assert!((after[0] - 0.4).abs() < 1e-9 && (after[1] - 0.1).abs() < 1e-9);
    assert_eq!(before, swapped(after));
    assert!(line.is_symmetrical() && line.is_good());
    // Not without a mirror.
    line.drag(Part::After(0), [0., 0.6], false);
    assert!(!line.is_symmetrical() && line.is_good());
    assert!(!line.has(Part::Point(0), true) && line.has(Part::Point(0), false));
}

#[test]
fn a_smooth_point_stays_smooth() {
    let mut line = read("squircle");
    line.drag(Part::Point(1), [0.4, 0.4], false);
    let long = |line: &Line| length(minus(line.points[1].before, line.points[1].at));
    let was = long(&line);
    line.drag(Part::After(1), [0.6, 0.41], false);
    let Point {
        at, before, after, ..
    } = line.points[1];
    assert!(is_opposite(minus(before, at), minus(after, at)));
    assert!((long(&line) - was).abs() < 1e-6);
    // A sharp one has two of its own.
    line.set_smooth(1, false, false);
    let before = line.points[1].before;
    line.drag(Part::After(1), [0.5, 0.6], false);
    assert_eq!(line.points[1].before, before);
    line.set_smooth(1, true, false);
    let Point {
        at, before, after, ..
    } = line.points[1];
    assert!(is_opposite(minus(before, at), minus(after, at)));
}

#[test]
fn points_are_added_without_a_change_and_removed_again() {
    let line = read("round");
    for (t, is_mirrored, count) in [
        (0.3, false, 3),
        (0.3, true, 4),
        (0.8, true, 4),
        (0.45, true, 3),
    ] {
        let mut more = line.clone();
        let new = more.add(0, t, is_mirrored).unwrap();
        assert_eq!(more.points.len(), count);
        assert!(apart(&line, &corner(&more)) < 0.002);
        let wanted = if t == 0.45 { 0.5 } else { t };
        let there = line.beziers()[0].eval(wanted);
        assert!(length(minus(more.points[new].at, place(there))) < 1e-9);
        assert_eq!(more.is_symmetrical(), is_mirrored);
        more.remove(new, is_mirrored);
        assert_eq!(more.points.len(), 2);
        assert!(apart(&line, &corner(&more)) < 0.02, "{t} {is_mirrored}");
    }
    // Nothing where there is a point already, and never too many.
    let mut line = read("squircle");
    assert_eq!(line.add(0, 0.999, true), None);
    while line.add_somewhere(None, true).is_some() {}
    assert!(!line.has_room(true) && line.is_good());
    assert_eq!(line.points.len(), MOST);
    let mut line = read("squircle");
    while line.add_somewhere(None, false).is_some() {}
    assert!(line.points.len() == MOST + 1 && line.is_good());
}

#[test]
fn any_shape_can_be_made_symmetrical() {
    for path in [
        "M0,1 L0.2,0.5 1,0",
        "M0,1 C0,0.2 0.1,0 1,0",
        "M0,0.5 C0,0.2 0.1,0 1,0",
        "M0,1 L0.7,0.7 0.2,0.1 1,0",
        "M0,1 L1,0",
    ] {
        let mut line = read(path);
        line.make_symmetrical();
        assert!(line.is_symmetrical() && line.is_good(), "{path}: {line:?}");
        let points = line.points.clone();
        line.make_symmetrical();
        let same = points.iter().zip(&line.points);
        assert_eq!(points.len(), line.points.len());
        assert!(same.clone().count() > 1);
        for (a, b) in same {
            assert!(length(minus(a.at, b.at)) < 1e-6, "{path}");
        }
    }
    // A valid corner starting at y = 0 must not divide by zero or produce NaN.
    let mut flat = read("M0,0 L1,0");
    flat.make_symmetrical();
    assert!(flat.is_symmetrical() && flat.is_good(), "{flat:?}");
    let all = flat.points.iter().flat_map(|p| [p.at, p.before, p.after]);
    assert!(all.flatten().all(|v| v.is_finite()), "{flat:?}");
}

#[test]
fn nothing_leaves_where_it_may_be() {
    let mut line = read("squircle");
    line.drag(Part::Point(1), [-3., 7.], false);
    line.drag(Part::After(0), [2., 9.], false);
    line.drag(Part::Point(0), [0.5, -4.], false);
    let all = line.points.iter().flat_map(|p| [p.at, p.before, p.after]);
    assert!(all.flatten().all(|v| (0.0..=1.0).contains(&v)));
    assert_eq!(line.points[0].at, [0., 0.05]);
    // For an animation, the time only goes on.
    let mut line = Line::read(Kind::Motion, &Value::text("bounce")).unwrap();
    line.drag(Part::Point(2), [0., 1.2], false);
    line.drag(Part::After(2), [-1., 3.], false);
    line.drag(Part::Before(3), [5., -3.], false);
    assert!(line.points[2].at[0] > line.points[1].at[0]);
    assert!(line.is_good(), "{line:?}");
}

/// Whatever somebody does, what is written is what redrawn takes, or it says so.
#[test]
fn a_thousand_moves_leave_nothing_that_is_refused() {
    let mut seed = 7u64;
    let mut next = |below: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize % below
    };
    for (kind, name) in [(Kind::Corner, "squircle"), (Kind::Motion, "ease")] {
        for is_mirrored in [kind == Kind::Corner, false] {
            let mut line = Line::read(kind, &Value::text(name)).unwrap();
            let mut refused = 0;
            for _ in 0..300 {
                let old = line.clone();
                let i = next(line.points.len());
                let part = [Part::Point(i), Part::Before(i), Part::After(i)][next(3)];
                let to = [next(120) as f64 / 100. - 0.1, next(120) as f64 / 100. - 0.1];
                match next(12) {
                    0 => _ = line.add_somewhere(Some(i), is_mirrored),
                    1 if line.can_remove(i) => line.remove(i, is_mirrored),
                    2 if line.can_remove(i) => line.set_smooth(i, next(2) == 0, is_mirrored),
                    _ if line.has(part, is_mirrored) => line.drag(part, to, is_mirrored),
                    _ => {}
                }
                assert!(!is_mirrored || line.is_symmetrical(), "{old:?} {line:?}");
                if !line.is_good() {
                    // Only a corner can cross itself.
                    assert_eq!(kind, Kind::Corner, "{part:?} {to:?} {old:?} {line:?}");
                    refused += 1;
                    line = old;
                }
            }
            assert!(refused < 200, "{kind:?} {refused}");
        }
    }
}

fn svg(inside: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">{inside}</svg>"#)
}

fn found(text: &str) -> Result<Vec<Value>, Useless> {
    let all = read_text(text, Kind::Corner)?;
    Ok(all.iter().map(Line::value).collect())
}

#[test]
fn lines_are_read_out_of_pictures() {
    let line = "M0,1 C0,0.4 0.4,0 1,0";
    let one = Ok(vec![Value::text(line)]);
    for inside in [
        r#"<path d="M0,100 C0,40 40,0 100,0"/>"#,
        r#"<path fill="none" stroke="red" d="M100 0C40 0 0 40 0 100"/>"#,
        // Wherever it was moved to, and in whichever size.
        r#"<g transform="translate(7 9) scale(.5)"><path stroke="red" d="M0,100 C0,40 40,0 100,0"/></g>"#,
        // Closed ones are not meant, and the same one counts once.
        r#"<rect width="100" height="100"/><path d="M0,100 C0,40 40,0 100,0"/><path d="M0,100 C0,40 40,0 100,0"/>"#,
        r##"<defs><path id="a" d="M0,100 C0,40 40,0 100,0"/></defs><use href="#a" stroke="red"/>"##,
    ] {
        assert_eq!(found(&svg(inside)), one, "{inside}");
    }
    assert_eq!(found("M0,100 C0,40 40,0 100,0"), one);
    // In its own place, upside down is another shape.
    let turned = r#"<path transform="rotate(180)" stroke="red" d="M0,100 L30,30 100,0"/>"#;
    assert_eq!(
        found(&svg(turned)),
        Ok(vec![Value::text("M0,1 L0.7,0.7 L1,0")])
    );
    let several =
        r#"<path stroke="red" d="M0,9 L9,0 M0,9 L2,2 9,0"/><polyline points="0,9 1,1 9,0"/>"#;
    assert_eq!(found(&svg(several)).unwrap().len(), 3);
    let many: String = (1..40)
        .map(|i| format!(r#"<polyline points="0,99 {i},1 99,0"/>"#))
        .collect();
    assert_eq!(found(&svg(&many)).unwrap().len(), OFFERED);
}

#[test]
fn a_line_of_many_points_becomes_one_of_few() {
    let points = superellipse(3.);
    let text: Vec<_> = points.iter().map(|[x, y]| format!("{x},{y}")).collect();
    let text = svg(&format!(r#"<polyline points="{}"/>"#, text.join(" ")));
    let all = read_text(&text, Kind::Corner).unwrap();
    assert!(all[0].points.len() < 8, "{:?}", all[0].points.len());
    assert!(apart(&all[0], &points) < 0.01);
}

#[test]
fn what_cannot_be_used_has_a_reason() {
    for (text, why) in [
        ("", Useless::NoPicture),
        ("hello", Useless::NoPicture),
        ("M0,1 L", Useless::NoPicture),
        ("<svg", Useless::NoPicture),
        ("<html></html>", Useless::NoPicture),
        (&svg(""), Useless::NoLine),
        (&svg("<path d='M0,1 X'/>"), Useless::NoLine),
        (
            &svg("<circle r='5'/><rect width='3' height='3'/>"),
            Useless::NoLine,
        ),
        (&svg("<text>Hello</text>"), Useless::NoLine),
        (&svg("<path d='M0,0 L9,9'/>"), Useless::NoneFits),
        (&svg("<path d='M0,1 L2,1 1,2 1,0'/>"), Useless::NoneFits),
        (&svg("<path d='M0,9 L1e30,0'/>"), Useless::NoneFits),
        (&" ".repeat(3 << 20), Useless::TooLarge),
    ] {
        let said = found(text).unwrap_err();
        let short: String = text.chars().take(150).collect();
        assert_eq!(said, why, "{short}");
    }
    let nowhere = Path::new("Z:/there/is/none.svg");
    assert_eq!(load(nowhere, Kind::Corner), Err(Useless::Unreadable));
    let folder = std::env::temp_dir();
    assert_eq!(load(&folder, Kind::Corner), Err(Useless::Unreadable));
}

/// Such as somebody could make to do harm.
#[test]
fn hostile_pictures_only_are_refused() {
    let line = "<path d='M0,9 L9,0'/>";
    let deep = 60_000;
    let within = format!("{}{line}{}", "<g>".repeat(deep), "</g>".repeat(deep));
    let _ = found(&svg(&within));
    let twice = |i: usize| {
        let all = format!("<use href='#a{i}'/>").repeat(10);
        format!("<g id='a{}'>{all}</g>", i + 1)
    };
    let laughs: String = (0..12).map(twice).collect();
    let laughs = format!("<g id='a0'>{line}</g>{laughs}<use href='#a12'/>");
    let _ = found(&svg(&laughs));
    let entities = "<!DOCTYPE svg [<!ENTITY a 'M0,9 L9,0'><!ENTITY b '&a;&a;&a;&a;&a;&a;'>\
        <!ENTITY c '&b;&b;&b;&b;&b;&b;'><!ENTITY d SYSTEM 'file:///C:/Windows/win.ini'>]>";
    let _ = found(&format!(
        "{entities}{}",
        svg("<path d='&c;'/><text>&d;</text>")
    ));
    let endless = svg("<g id='a'><use href='#a'/></g>");
    let _ = found(&endless);
    let points: String = (0..100_000)
        .map(|i| format!("{i},{} ", 100_000 - i))
        .collect();
    let _ = found(&svg(&format!("<polyline points='{points}'/>")));
}

/// Files beside it are left alone, even if they have a line.
#[test]
fn nothing_beside_a_picture_is_read() {
    let folder = std::env::temp_dir().join(format!("redrawn-gui-{}-svg", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let other = folder.join("other.svg");
    std::fs::write(&other, svg("<path d='M0,9 L9,0'/>")).unwrap();
    let inside = format!(
        "<image href='{0}' width='9' height='9'/><image href='other.svg' width='9' height='9'/>\
         <use href='other.svg#a'/><style>@import url('{0}');</style>",
        other.display()
    );
    let file = folder.join("file.svg");
    std::fs::write(&file, svg(&inside)).unwrap();
    assert_eq!(load(&file, Kind::Corner), Err(Useless::NoLine));
    std::fs::write(&file, [0x1f, 0x8b, 8, 0]).unwrap();
    assert_eq!(load(&file, Kind::Corner), Err(Useless::NoPicture));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_template_comes_back_as_it_was() {
    let corner = read("squircle");
    let bounce = Line::read(Kind::Motion, &Value::text("bounce")).unwrap();
    for line in [corner, bounce] {
        let text = template(&line, "Change <this> & save");
        let back = read_text(&text, line.kind).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].value(), line.value());
    }
}
