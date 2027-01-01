use super::*;
use crate::looks::words::LookChange;

fn words(given: &str) -> LookWords {
    LookChange::read(given)
        .unwrap_or_else(|e| panic!("{}", e.message()))
        .says
}

fn stands(given: &str) -> Vec<i64> {
    let Some(Fill::Gradient(gradient)) = words(given).fill.as_ref().map(fill) else {
        panic!("{given} is no gradient");
    };
    gradient.stops.into_iter().map(|(at, _)| at).collect()
}

#[test]
fn colours_stand_evenly_between_those_said_to_stand_somewhere() {
    for (given, at) in [
        ("fill bg1 > bg2", vec![0, 100_000]),
        ("fill bg1 > bg2 > tx1", vec![0, 50_000, 100_000]),
        (
            "fill bg1 10% > bg2 > tx1 > tx2 70%",
            vec![10_000, 30_000, 50_000, 70_000],
        ),
        ("fill bg1 > bg2 80% > tx1", vec![0, 80_000, 100_000]),
    ] {
        assert_eq!(stands(given), at, "{given}");
    }
}

#[test]
fn a_corner_is_as_many_points_on_any_size_and_half_the_side_at_most() {
    let points = |w: f64, h: f64| (emu(w), emu(h));
    assert_eq!(adjustment(6.0, points(200.0, 60.0)), 10_000);
    assert_eq!(adjustment(6.0, points(24.0, 600.0)), 25_000);
    assert_eq!(adjustment(6.0, points(10.0, 10.0)), 50_000);
    assert_eq!(adjustment(6.0, (0, 0)), 50_000);
    assert_eq!(adjustment(0.0, points(10.0, 10.0)), 0);
}
