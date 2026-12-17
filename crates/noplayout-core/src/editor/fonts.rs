//! Font embedding policy (ADR 0147 §6–§9, ADR 0158): a bounded std-only sfnt reader for raw
//! TTF/OTF `OS/2.fsType`, Robin's bit table and malformed-case table, reviewed records for the
//! bundled WOFF2 fonts (verified by exact SHA-256 at use), and two independent gates: the flag
//! gate and the licence gate. Unknown fails closed; system fonts are never listed or embedded.
use crate::designed::{
    EmbeddingSource, EmbeddingVerdict, FontEmbedding, FontExtension, FontMediaType, FontRecord,
    FontStyle, LicenceVerdict,
};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

/// Apple Color Emoji is ~190 MB; nothing we embed is anywhere near this.
pub const MAX_FONT_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontReadError {
    TooLarge,
    /// `wOFF`, `wOF2`, `ttcf`, `true`, `typ1` or anything else that is not a single sfnt.
    UnsupportedContainer,
    Malformed(&'static str),
    NoOs2,
    DuplicateOs2,
    UnknownOs2Version(u16),
}
impl FontReadError {
    pub fn reason(self) -> String {
        match self {
            Self::TooLarge => "font file is too large".into(),
            Self::UnsupportedContainer => {
                "unsupported font container (only single TTF/OTF files are read)".into()
            }
            Self::Malformed(what) => format!("malformed font: {what}"),
            Self::NoOs2 => "font has no OS/2 table".into(),
            Self::DuplicateOs2 => "font has more than one OS/2 table".into(),
            Self::UnknownOs2Version(v) => format!("unknown OS/2 table version {v}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outlines {
    TrueType,
    Cff,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FsTypeReading {
    pub outlines: Outlines,
    pub os2_version: u16,
    pub os2_length: u32,
    /// Full `fsType` word; `short_table` says the OS/2 table was shorter than its version's
    /// size (legitimate for v0; `fsType` is still at offset 8).
    pub fs_type: u16,
    pub short_table: bool,
}

fn be_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]))
}
fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *bytes.get(at)?,
        *bytes.get(at + 1)?,
        *bytes.get(at + 2)?,
        *bytes.get(at + 3)?,
    ]))
}
fn os2_size(version: u16) -> u32 {
    match version {
        0 => 78,
        1 => 86,
        2..=4 => 96,
        _ => 100,
    }
}

/// Read `OS/2.fsType` from one raw TTF/OTF. Every offset is checked; nothing but `fsType` is
/// interpreted (directory order and checksums are deliberately not enforced, Robin §1.2).
pub fn read_fs_type(bytes: &[u8]) -> Result<FsTypeReading, FontReadError> {
    if bytes.len() > MAX_FONT_BYTES {
        return Err(FontReadError::TooLarge);
    }
    let outlines = match bytes.get(0..4) {
        Some([0x00, 0x01, 0x00, 0x00]) => Outlines::TrueType,
        Some(b"OTTO") => Outlines::Cff,
        _ => return Err(FontReadError::UnsupportedContainer),
    };
    let num_tables = be_u16(bytes, 4).ok_or(FontReadError::Malformed("short header"))?;
    if num_tables == 0 {
        return Err(FontReadError::Malformed("no tables"));
    }
    let directory_end = 12u64 + 16 * u64::from(num_tables);
    if directory_end > bytes.len() as u64 {
        return Err(FontReadError::Malformed("table directory exceeds file"));
    }
    let mut os2: Option<(u32, u32)> = None;
    for index in 0..usize::from(num_tables) {
        let record = 12 + 16 * index;
        let tag = &bytes[record..record + 4];
        let offset = be_u32(bytes, record + 8).ok_or(FontReadError::Malformed("short record"))?;
        let length = be_u32(bytes, record + 12).ok_or(FontReadError::Malformed("short record"))?;
        if u64::from(offset) + u64::from(length) > bytes.len() as u64 {
            return Err(FontReadError::Malformed("table extent exceeds file"));
        }
        if tag == b"OS/2" {
            if os2.is_some() {
                return Err(FontReadError::DuplicateOs2);
            }
            os2 = Some((offset, length));
        }
    }
    let (offset, length) = os2.ok_or(FontReadError::NoOs2)?;
    if length < 10 {
        return Err(FontReadError::Malformed("OS/2 table shorter than fsType"));
    }
    let start = offset as usize;
    let version = be_u16(bytes, start).ok_or(FontReadError::Malformed("OS/2 version"))?;
    if version > 5 {
        return Err(FontReadError::UnknownOs2Version(version));
    }
    let fs_type = be_u16(bytes, start + 8).ok_or(FontReadError::Malformed("OS/2 fsType"))?;
    Ok(FsTypeReading {
        outlines,
        os2_version: version,
        os2_length: length,
        fs_type,
        short_table: length < os2_size(version),
    })
}

/// The usage sub-field after Robin's precedence rules; `Err` is a hold-out with its reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Usage {
    Installable,
    Editable,
    PreviewPrint,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagGate {
    pub usage: Usage,
    /// Bit 8: compatible with M5's full-file embedding; recorded so a future subsetter refuses.
    pub no_subsetting: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldOut {
    Restricted,
    BitmapOnly,
    ReservedBitZero,
    ReservedBits,
    InvalidCombination,
}
impl HoldOut {
    pub fn reason(self) -> &'static str {
        match self {
            Self::Restricted => "fsType restricted licence embedding",
            Self::BitmapOnly => "fsType bitmap-only embedding (outlines may not be embedded)",
            Self::ReservedBitZero => "fsType reserved bit 0 is set",
            Self::ReservedBits => "fsType reserved bits are set",
            Self::InvalidCombination => "fsType permission bits are not mutually exclusive",
        }
    }
}

pub fn flag_gate(reading: &FsTypeReading) -> Result<FlagGate, HoldOut> {
    let fs = reading.fs_type;
    let version = reading.os2_version;
    if fs & 0x0001 != 0 {
        return Err(HoldOut::ReservedBitZero);
    }
    // v0–1: bits 4–15 must be ignored; v2+: reserved bits 4–7 and 10–15 must be zero.
    let upper_applies = version >= 2;
    if upper_applies && fs & 0xFCF0 != 0 {
        return Err(HoldOut::ReservedBits);
    }
    if upper_applies && fs & 0x0200 != 0 {
        return Err(HoldOut::BitmapOnly);
    }
    let no_subsetting = upper_applies && fs & 0x0100 != 0;
    let usage_bits = fs & 0x000E;
    // M5 conservatively refuses ANY combination containing restricted, every version.
    if usage_bits & 0x0002 != 0 {
        return Err(HoldOut::Restricted);
    }
    let usage = if version >= 3 {
        match usage_bits {
            0x0000 => Usage::Installable,
            0x0004 => Usage::PreviewPrint,
            0x0008 => Usage::Editable,
            _ => return Err(HoldOut::InvalidCombination),
        }
    } else {
        // v0–2: least-restrictive precedence installable > editable > preview & print.
        if usage_bits == 0 {
            Usage::Installable
        } else if usage_bits & 0x0008 != 0 {
            Usage::Editable
        } else {
            Usage::PreviewPrint
        }
    };
    Ok(FlagGate {
        usage,
        no_subsetting,
    })
}

/// Licence evidence E can verify without a human: byte-identical OFL texts shipped with Barlow.
const KNOWN_OFL_HASHES: &[&str] = &[
    // fixtures/basketball-ograf-package/*/lib/fonts/OFL-Barlow.txt (fontsource copy)
    "4877e0c1b66f0b16cc3ebc4801c4def24c06252f618b9229428b20c7387aa0c0",
    // fixtures/designed/fonts/OFL-Barlow.txt (google/fonts ofl/barlow/OFL.txt @ 89f5431f)
    "186d750eb496a4c17a76385f82be6aea2ac1cf2de074a811d63786cf374ea73f",
];

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}
pub fn licence_verdict(licence_hash: Option<&str>, attested: bool) -> LicenceVerdict {
    match licence_hash {
        Some(h) if KNOWN_OFL_HASHES.contains(&h) => LicenceVerdict::Verified,
        _ if attested => LicenceVerdict::Attested,
        _ => LicenceVerdict::Unknown,
    }
}

/// Both gates for raw TTF/OTF bytes. Preview/print and editable need REVIEWED licence
/// evidence; installable accepts the designer's explicit redistribution confirmation.
pub fn sfnt_embedding(bytes: &[u8], licence: LicenceVerdict) -> FontEmbedding {
    let reading = match read_fs_type(bytes) {
        Ok(reading) => reading,
        Err(error) => {
            return FontEmbedding {
                verdict: EmbeddingVerdict::Unknown,
                fs_type: None,
                source: EmbeddingSource::Unknown,
                licence,
                reason: error.reason(),
            };
        }
    };
    let (verdict, reason) = match (flag_gate(&reading), licence) {
        (Err(hold), _) => (EmbeddingVerdict::Forbidden, hold.reason().to_string()),
        (Ok(gate), LicenceVerdict::Unknown) => (
            EmbeddingVerdict::Forbidden,
            format!(
                "{} font without redistribution licence evidence",
                usage_name(gate.usage)
            ),
        ),
        (
            Ok(FlagGate {
                usage: Usage::Installable,
                ..
            }),
            LicenceVerdict::Verified | LicenceVerdict::Attested,
        ) => (
            EmbeddingVerdict::Allowed,
            "installable fsType with redistribution licence".into(),
        ),
        (Ok(gate), LicenceVerdict::Verified) => (
            EmbeddingVerdict::Allowed,
            format!(
                "{} fsType with reviewed redistribution licence",
                usage_name(gate.usage)
            ),
        ),
        (Ok(gate), LicenceVerdict::Attested) => (
            EmbeddingVerdict::Forbidden,
            format!(
                "{} fsType needs reviewed licence evidence, not only a confirmation",
                usage_name(gate.usage)
            ),
        ),
    };
    FontEmbedding {
        verdict,
        fs_type: Some(reading.fs_type),
        source: EmbeddingSource::Sfnt,
        licence,
        reason,
    }
}
fn usage_name(usage: Usage) -> &'static str {
    match usage {
        Usage::Installable => "installable",
        Usage::Editable => "editable",
        Usage::PreviewPrint => "preview & print",
    }
}

/// One shipped font: its reviewed record plus the exact bytes the binary carries. Robin's
/// FontTools extraction (OS/2 v4, fsType 0x0000, OFL) is the evidence for the WOFF2 files;
/// the Rust reader does NOT parse WOFF2 and the record says so (`source: reviewed`).
#[derive(Debug, Clone)]
pub struct BundledFont {
    pub record: FontRecord,
    pub bytes: &'static [u8],
    pub licence: &'static [u8],
}

macro_rules! barlow_woff2 {
    ($file:literal, $hash:expr, $family:literal, $weight:literal) => {
        (
            include_bytes!(concat!(
                "../../../../fixtures/basketball-ograf-package/_dev/shared/fonts/",
                $file
            )) as &'static [u8],
            $hash,
            $family,
            $weight,
        )
    };
}
const BARLOW_OFL: &[u8] = include_bytes!(
    "../../../../fixtures/basketball-ograf-package/_dev/shared/fonts/OFL-Barlow.txt"
);
const UPSTREAM_OFL: &[u8] = include_bytes!("../../../../fixtures/designed/fonts/OFL-Barlow.txt");
const BARLOW_SEMIBOLD_TTF: &[u8] =
    include_bytes!("../../../../fixtures/designed/fonts/Barlow-SemiBold.ttf");
/// ADR 0147 §8: the known fallback is Barlow SemiBold (fontsource WOFF2).
pub const FALLBACK_HASH: &str = "4b52ddd4836b592df0e4832b8286956883cdc651b015126bdd18f184b7f90cc3";

fn verify_bundled() -> Vec<BundledFont> {
    let reviewed: [(&'static [u8], &str, &str, u16); 7] = [
        barlow_woff2!(
            "barlow-latin-500-normal.woff2",
            "cd759df8ef9efc98fee14307b4eb5ba27f08b1f8f2f3ad2872432e25c89907a8",
            "Barlow",
            500
        ),
        barlow_woff2!(
            "barlow-latin-600-normal.woff2",
            FALLBACK_HASH,
            "Barlow",
            600
        ),
        barlow_woff2!(
            "barlow-latin-700-normal.woff2",
            "2d797dd8b35dcb3413e1af9d7052b3f4f8c341a147cdcb01f4f06af80db53289",
            "Barlow",
            700
        ),
        barlow_woff2!(
            "barlow-condensed-latin-500-normal.woff2",
            "460f141ec8f6c9a1516bfd2bd9fe71656246d7a9d04a0955faf53158d8970c4c",
            "Barlow Condensed",
            500
        ),
        barlow_woff2!(
            "barlow-condensed-latin-600-normal.woff2",
            "215a93c696f442034a46fbb382958f753fda60e30490683aeea6b235fcbb2b66",
            "Barlow Condensed",
            600
        ),
        barlow_woff2!(
            "barlow-condensed-latin-700-normal.woff2",
            "3787a5a419171630e6890cfa47c4da067474d005cd0ff8dc11ec090fdc3ee2b8",
            "Barlow Condensed",
            700
        ),
        barlow_woff2!(
            "barlow-condensed-latin-800-normal.woff2",
            "2515494e8cc2ca07c86ea78766cfa104b796aa6ed5d66821c01d51dbb0b52bce",
            "Barlow Condensed",
            800
        ),
    ];
    let mut fonts = Vec::new();
    let ofl_hash = sha256(BARLOW_OFL);
    for (bytes, hash, family, weight) in reviewed {
        // Hash mismatch makes the record unknown: the font is simply not listed.
        if sha256(bytes) != hash || !KNOWN_OFL_HASHES.contains(&ofl_hash.as_str()) {
            tracing::error!(
                hash,
                "bundled font bytes do not match their reviewed record"
            );
            continue;
        }
        fonts.push(BundledFont {
            record: FontRecord {
                hash: hash.into(),
                family: family.into(),
                style: FontStyle::Normal,
                weight,
                media_type: FontMediaType::Woff2,
                extension: FontExtension::Woff2,
                licence_hash: Some(ofl_hash.clone()),
                embedding: FontEmbedding {
                    verdict: EmbeddingVerdict::Allowed,
                    fs_type: Some(0),
                    source: EmbeddingSource::Reviewed,
                    licence: LicenceVerdict::Verified,
                    reason: "Reviewed Barlow WOFF2 hash (OS/2 v4, fsType 0x0000) and OFL notice"
                        .into(),
                },
            },
            bytes,
            licence: BARLOW_OFL,
        });
    }
    // The upstream TTF is read by the sfnt reader at runtime, not trusted by record alone.
    let ttf_hash = sha256(BARLOW_SEMIBOLD_TTF);
    let upstream_ofl = sha256(UPSTREAM_OFL);
    let embedding = sfnt_embedding(
        BARLOW_SEMIBOLD_TTF,
        licence_verdict(Some(&upstream_ofl), false),
    );
    if ttf_hash == "86577cb32f8abe3673db53ca0f4221e6856751a4f6730c867e00f720f8bb1fc5"
        && embedding.verdict == EmbeddingVerdict::Allowed
    {
        fonts.push(BundledFont {
            record: FontRecord {
                hash: ttf_hash,
                family: "Barlow".into(),
                style: FontStyle::Normal,
                weight: 600,
                media_type: FontMediaType::Ttf,
                extension: FontExtension::Ttf,
                licence_hash: Some(upstream_ofl),
                embedding,
            },
            bytes: BARLOW_SEMIBOLD_TTF,
            licence: UPSTREAM_OFL,
        });
    } else {
        tracing::error!("bundled Barlow TTF failed its own hash or fsType verification");
    }
    fonts
}

/// Shipped fonts whose bytes verified against their reviewed records at first use.
pub fn bundled() -> &'static [BundledFont] {
    static FONTS: OnceLock<Vec<BundledFont>> = OnceLock::new();
    FONTS.get_or_init(verify_bundled)
}
pub fn bundled_by_hash(hash: &str) -> Option<&'static BundledFont> {
    bundled().iter().find(|f| f.record.hash == hash)
}
/// The licensed fallback copied into every package that needs one (ADR 0147 §9). `None`
/// only if the binary's own Barlow bytes failed verification, which refuses export.
pub fn fallback() -> Option<&'static BundledFont> {
    bundled_by_hash(FALLBACK_HASH)
}

/// Authoritative record for a font the document claims: bundled records win; raw TTF/OTF
/// bytes are read; a WOFF2 that is not a reviewed hash, or absent bytes, is unknown.
pub fn resolve(claimed: &FontRecord, bytes: Option<&[u8]>, attested: bool) -> FontRecord {
    if let Some(bundled) = bundled_by_hash(&claimed.hash) {
        return bundled.record.clone();
    }
    let mut record = claimed.clone();
    let Some(bytes) = bytes else {
        record.embedding = FontEmbedding {
            verdict: EmbeddingVerdict::Unknown,
            fs_type: None,
            source: EmbeddingSource::Unknown,
            licence: LicenceVerdict::Unknown,
            reason: "font bytes are not available to the engine".into(),
        };
        return record;
    };
    let actual = sha256(bytes);
    if actual != claimed.hash {
        record.embedding = FontEmbedding {
            verdict: EmbeddingVerdict::Unknown,
            fs_type: None,
            source: EmbeddingSource::Unknown,
            licence: LicenceVerdict::Unknown,
            reason: "font bytes do not match the declared hash".into(),
        };
        return record;
    }
    let licence = licence_verdict(claimed.licence_hash.as_deref(), attested);
    record.embedding = match claimed.extension {
        FontExtension::Ttf | FontExtension::Otf => sfnt_embedding(bytes, licence),
        FontExtension::Woff2 => FontEmbedding {
            verdict: EmbeddingVerdict::Unknown,
            fs_type: None,
            source: EmbeddingSource::Unknown,
            licence,
            reason: "WOFF2 is only accepted as a reviewed bundled font".into(),
        },
    };
    record
}

#[cfg(test)]
mod tests {
    use super::*;

    fn barlow() -> Vec<u8> {
        BARLOW_SEMIBOLD_TTF.to_vec()
    }
    /// Offset of `OS/2.fsType` inside the fixture, found through the directory like the reader.
    fn fs_type_offset(bytes: &[u8]) -> usize {
        let n = usize::from(be_u16(bytes, 4).unwrap());
        (0..n)
            .map(|i| 12 + 16 * i)
            .find(|r| &bytes[*r..*r + 4] == b"OS/2")
            .map(|r| be_u32(bytes, r + 8).unwrap() as usize + 8)
            .unwrap()
    }
    fn patched(fs_type: u16, version: Option<u16>) -> Vec<u8> {
        let mut bytes = barlow();
        let at = fs_type_offset(&bytes);
        bytes[at..at + 2].copy_from_slice(&fs_type.to_be_bytes());
        if let Some(v) = version {
            bytes[at - 8..at - 6].copy_from_slice(&v.to_be_bytes());
        }
        bytes
    }

    #[test]
    fn upstream_barlow_reads_os2_v4_installable_and_is_allowed_with_its_ofl() {
        let bytes = barlow();
        assert_eq!(
            sha256(&bytes),
            "86577cb32f8abe3673db53ca0f4221e6856751a4f6730c867e00f720f8bb1fc5"
        );
        let reading = read_fs_type(&bytes).unwrap();
        assert_eq!(reading.outlines, Outlines::TrueType);
        assert_eq!(reading.os2_version, 4);
        assert_eq!(reading.fs_type, 0);
        assert!(!reading.short_table);
        assert_eq!(
            flag_gate(&reading),
            Ok(FlagGate {
                usage: Usage::Installable,
                no_subsetting: false
            })
        );
        let e = sfnt_embedding(&bytes, licence_verdict(Some(&sha256(UPSTREAM_OFL)), false));
        assert_eq!(e.verdict, EmbeddingVerdict::Allowed);
        assert_eq!(e.source, EmbeddingSource::Sfnt);
        assert_eq!(e.licence, LicenceVerdict::Verified);
        // Installable without any licence evidence falls back (Robin §1.4).
        let e = sfnt_embedding(&bytes, LicenceVerdict::Unknown);
        assert_eq!(e.verdict, EmbeddingVerdict::Forbidden);
        // The designer's explicit confirmation is enough for installable only.
        assert_eq!(
            sfnt_embedding(&bytes, LicenceVerdict::Attested).verdict,
            EmbeddingVerdict::Allowed
        );
    }

    #[test]
    fn every_permission_bit_combination_follows_robins_table() {
        // v4 (v3+ rules): exactly 0, 2, 4, 8 are valid usage values.
        let v4 = |fs: u16| flag_gate(&read_fs_type(&patched(fs, None)).unwrap());
        assert_eq!(v4(0x0000).unwrap().usage, Usage::Installable);
        assert_eq!(v4(0x0002), Err(HoldOut::Restricted));
        assert_eq!(v4(0x0004).unwrap().usage, Usage::PreviewPrint);
        assert_eq!(v4(0x0008).unwrap().usage, Usage::Editable);
        assert_eq!(v4(0x0006), Err(HoldOut::Restricted), "Futura/GillSans case");
        assert_eq!(v4(0x000C), Err(HoldOut::InvalidCombination));
        assert_eq!(v4(0x0001), Err(HoldOut::ReservedBitZero));
        assert_eq!(
            v4(0x0100).unwrap(),
            FlagGate {
                usage: Usage::Installable,
                no_subsetting: true
            }
        );
        assert_eq!(v4(0x0200), Err(HoldOut::BitmapOnly));
        assert_eq!(v4(0x0010), Err(HoldOut::ReservedBits));
        assert_eq!(v4(0x0400), Err(HoldOut::ReservedBits));
        // v1: bits 4–15 ignored; multiple bits take the least restrictive (Brush Script 0x0006
        // is held out anyway because restricted is present; ZapfDingbats 0x000E likewise).
        let v1 = |fs: u16| flag_gate(&read_fs_type(&patched(fs, Some(1))).unwrap());
        assert_eq!(v1(0x0400).unwrap().usage, Usage::Installable);
        assert_eq!(v1(0x0200).unwrap().usage, Usage::Installable);
        assert_eq!(v1(0x000C).unwrap().usage, Usage::Editable);
        assert_eq!(v1(0x0006), Err(HoldOut::Restricted));
        assert_eq!(v1(0x000E), Err(HoldOut::Restricted));
        // v2 applies the upper flags but keeps legacy precedence.
        let v2 = |fs: u16| flag_gate(&read_fs_type(&patched(fs, Some(2))).unwrap());
        assert_eq!(v2(0x000C).unwrap().usage, Usage::Editable);
        assert_eq!(v2(0x0200), Err(HoldOut::BitmapOnly));
        // Preview/print and editable need REVIEWED evidence, not only a confirmation.
        let pp = patched(0x0004, None);
        assert_eq!(
            sfnt_embedding(&pp, LicenceVerdict::Attested).verdict,
            EmbeddingVerdict::Forbidden
        );
        assert_eq!(
            sfnt_embedding(&pp, LicenceVerdict::Verified).verdict,
            EmbeddingVerdict::Allowed
        );
        assert_eq!(
            sfnt_embedding(&patched(0x0002, None), LicenceVerdict::Verified).verdict,
            EmbeddingVerdict::Forbidden
        );
    }

    #[test]
    fn malformed_and_unsupported_files_fail_closed_as_unknown() {
        let bytes = barlow();
        let at = fs_type_offset(&bytes);
        let mut woff2 = bytes.clone();
        woff2[..4].copy_from_slice(b"wOF2");
        let mut ttc = bytes.clone();
        ttc[..4].copy_from_slice(b"ttcf");
        let mut apple = bytes.clone();
        apple[..4].copy_from_slice(b"true");
        assert_eq!(
            read_fs_type(&woff2),
            Err(FontReadError::UnsupportedContainer)
        );
        assert_eq!(read_fs_type(&ttc), Err(FontReadError::UnsupportedContainer));
        assert_eq!(
            read_fs_type(&apple),
            Err(FontReadError::UnsupportedContainer)
        );
        assert_eq!(read_fs_type(b""), Err(FontReadError::UnsupportedContainer));
        let mut none = bytes.clone();
        none[4..6].copy_from_slice(&0u16.to_be_bytes());
        assert_eq!(
            read_fs_type(&none),
            Err(FontReadError::Malformed("no tables"))
        );
        let mut many = bytes.clone();
        many[4..6].copy_from_slice(&u16::MAX.to_be_bytes());
        assert!(matches!(
            read_fs_type(&many),
            Err(FontReadError::Malformed(_))
        ));
        // Truncated inside the OS/2 table: extents are checked before any read.
        assert!(matches!(
            read_fs_type(&bytes[..at]),
            Err(FontReadError::Malformed(_))
        ));
        // Future OS/2 version is unknown, not guessed.
        assert_eq!(
            read_fs_type(&patched(0, Some(6))),
            Err(FontReadError::UnknownOs2Version(6))
        );
        // A table record whose extent overflows u32 arithmetic cannot pass.
        let mut overflow = bytes.clone();
        let n = usize::from(be_u16(&overflow, 4).unwrap());
        let os2_record = (0..n)
            .map(|i| 12 + 16 * i)
            .find(|r| &overflow[*r..*r + 4] == b"OS/2")
            .unwrap();
        overflow[os2_record + 8..os2_record + 12].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(matches!(
            read_fs_type(&overflow),
            Err(FontReadError::Malformed(_))
        ));
        // Renaming the OS/2 tag removes the table; a second copy duplicates it.
        let mut missing = bytes.clone();
        missing[os2_record..os2_record + 4].copy_from_slice(b"OS/3");
        assert_eq!(read_fs_type(&missing), Err(FontReadError::NoOs2));
        let mut duplicate = bytes.clone();
        let other = (0..n)
            .map(|i| 12 + 16 * i)
            .find(|r| &duplicate[*r..*r + 4] != b"OS/2")
            .unwrap();
        let record = duplicate[os2_record..os2_record + 16].to_vec();
        duplicate[other..other + 16].copy_from_slice(&record);
        assert_eq!(read_fs_type(&duplicate), Err(FontReadError::DuplicateOs2));
        assert_eq!(
            read_fs_type(&vec![0u8; MAX_FONT_BYTES + 1]),
            Err(FontReadError::TooLarge)
        );
        // Every failure resolves to the unknown verdict with the reason, never allowed.
        for bad in [woff2, ttc, missing] {
            let e = sfnt_embedding(&bad, LicenceVerdict::Verified);
            assert_eq!(e.verdict, EmbeddingVerdict::Unknown);
            assert_eq!(e.fs_type, None);
        }
    }

    #[test]
    fn bundled_fonts_verify_their_reviewed_hashes_and_the_fallback_exists() {
        let fonts = bundled();
        assert_eq!(fonts.len(), 8, "seven reviewed WOFF2 plus the upstream TTF");
        for font in fonts {
            assert_eq!(sha256(font.bytes), font.record.hash);
            assert_eq!(font.record.embedding.verdict, EmbeddingVerdict::Allowed);
            assert_eq!(
                font.record.licence_hash.as_deref(),
                Some(sha256(font.licence).as_str())
            );
        }
        let fallback = fallback().unwrap();
        assert_eq!(fallback.record.family, "Barlow");
        assert_eq!(fallback.record.weight, 600);
        assert_eq!(fallback.record.embedding.source, EmbeddingSource::Reviewed);
        // A claimed record for a bundled hash is replaced by the reviewed one, whatever it says.
        let mut lie = fallback.record.clone();
        lie.embedding.reason = "trust me".into();
        lie.weight = 100;
        assert_eq!(resolve(&lie, None, true), fallback.record);
        // Unknown WOFF2 bytes are never trusted, even with a confirmation.
        let mut stranger = fallback.record.clone();
        stranger.hash = sha256(b"not a reviewed font");
        let resolved = resolve(&stranger, Some(b"not a reviewed font"), true);
        assert_eq!(resolved.embedding.verdict, EmbeddingVerdict::Unknown);
        // Bytes that do not match the declared hash are unknown too.
        let mut mismatch = stranger.clone();
        mismatch.extension = FontExtension::Ttf;
        mismatch.media_type = FontMediaType::Ttf;
        assert_eq!(
            resolve(&mismatch, Some(BARLOW_SEMIBOLD_TTF), true)
                .embedding
                .verdict,
            EmbeddingVerdict::Unknown
        );
        assert_eq!(
            resolve(&mismatch, None, true).embedding.verdict,
            EmbeddingVerdict::Unknown
        );
    }
}
