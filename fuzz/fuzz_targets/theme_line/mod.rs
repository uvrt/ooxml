//! The width of the theme's first line for the chart targets, whose input is a chart part alone.

/// None stated, widths a theme may state, and numbers it may not, which must not panic either.
const WIDTHS: [Option<f64>; 12] = [
    None,
    Some(0.0),
    Some(1.0),
    Some(6_350.0),
    Some(12_700.0),
    Some(12_700.5),
    Some(20_116_800.0),
    Some(-12_700.0),
    Some(1e300),
    Some(f64::MAX),
    Some(f64::INFINITY),
    Some(f64::NAN),
];

/// The width `data` stands for: its length picks one, so that every input stays a whole XML
/// part and a mutation of a byte more or less tries the next.
pub fn first_line(data: &[u8]) -> Option<f64> {
    WIDTHS[data.len() % WIDTHS.len()]
}
