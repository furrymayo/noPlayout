//! Test support shared by the editor modules: a real (stored, uncompressed) PNG encoder so
//! thumbnails are genuine files, the contract example document and a playable fake runtime.
use crate::designed::{Document, parse_document};
use std::path::PathBuf;

pub fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
pub fn example_document() -> Document {
    let bytes = std::fs::read(repo().join("fixtures/designed/contract-example/document.json"))
        .expect("contract example");
    parse_document(&bytes).expect("contract example validates")
}
pub fn example_asset() -> Vec<u8> {
    std::fs::read(repo().join(
        "fixtures/designed/contract-example/assets/9f2d716007711a324942a2702010d33b6c986b3c6614deb09963b99476e8e7e3.png",
    ))
    .expect("contract example asset")
}
/// A runtime that satisfies the artifact classifier and the standalone scan.
pub const PLAYABLE_RUNTIME: &str = "// fake Designed runtime for tests\nfunction createDesignedRuntime(doc, injection) { return { load() {}, playAction() {}, stopAction() {}, updateAction() {}, customAction() {}, dispose() {} }; }\nexport { createDesignedRuntime };\n";

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}
fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}
/// Opaque single-colour RGB PNG of `width`×`height`, zlib "stored" blocks, valid CRCs/Adler.
pub fn solid_png(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((width as usize * 3 + 1) * height as usize);
    let mut row = vec![0u8]; // filter: none
    for _ in 0..width {
        row.extend_from_slice(&rgb);
    }
    for _ in 0..height {
        raw.extend_from_slice(&row);
    }
    let mut zlib = vec![0x78, 0x01];
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    for (index, block) in raw.chunks(65535).enumerate() {
        let last = index == raw.len().div_ceil(65535) - 1;
        zlib.push(u8::from(last));
        zlib.extend_from_slice(&(block.len() as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    png
}
pub fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("np-editor-{label}-{}", crate::new_token()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
