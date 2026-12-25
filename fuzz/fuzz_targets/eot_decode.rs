//! PowerPoint's embedded faces: no `.fntdata` payload panics the EOT reader. Each input is
//! decoded as an EOT container (header, XOR, MicroType Express), and what it decodes to is
//! read into a measure table as a deck's embedded face is; and each input is read as a font
//! file whose face's table directory is at an offset its first byte names, as an installed
//! collection's member is read in place, and at a weight, as a variable face is.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_fonts::{decode_eot, face_fs_type, metrics_from_faces, metrics_from_sources, Source};

fuzz_target!(|data: &[u8]| {
    let at = usize::from(data.first().copied().unwrap_or(0));
    let source = |bold, at, weight| Source {
        slot: (bold, false),
        data,
        at,
        weight,
    };
    let _ = metrics_from_sources("fuzz", &[source(false, at, None), source(true, 0, Some(300))]);
    let Ok(font) = decode_eot(data) else {
        return;
    };
    let _ = face_fs_type(&font);
    let _ = metrics_from_faces("fuzz", &[((false, false), &font), ((true, false), &font)]);
});
