//! PowerPoint's embedded faces: no `.fntdata` payload panics the EOT reader. Each input is
//! decoded as an EOT container (header, XOR, MicroType Express), and what it decodes to is
//! read into a measure table as a deck's embedded face is.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_fonts::{decode_eot, face_fs_type, metrics_from_faces};

fuzz_target!(|data: &[u8]| {
    let Ok(font) = decode_eot(data) else {
        return;
    };
    let _ = face_fs_type(&font);
    let _ = metrics_from_faces("fuzz", &[((false, false), &font), ((true, false), &font)]);
});
