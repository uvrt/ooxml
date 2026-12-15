//! `crc32` against zlib's (`zlib.crc32`, tools/pyfmt_cases.py): the one CRC-32 every crate
//! uses (a ZIP entry's, a cursor's tag, a PNG chunk's).

use std::fmt::Write as _;

#[test]
fn crc32_is_zlib_s() {
    let cases = include_str!("../data/crc32.txt");
    let mut checked = 0;
    for line in cases.lines() {
        let (hex, want) = line.split_once(' ').expect("data and crc");
        let data: Vec<u8> = if hex == "-" {
            Vec::new()
        } else {
            (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
                .collect()
        };
        let mut got = String::new();
        write!(got, "{:08x}", ooxml_zip::crc32(&data)).expect("writes");
        assert_eq!(got, want, "{hex}");
        checked += 1;
    }
    assert!(checked >= 100, "{checked}");
}
