//! ADR 0127 §1–3, §5: framing and the command grammar, driven by Robin's fixture file
//! (`tests/fixtures/rosstalk/`): sections A, B and D are hard passes, C is provisional until a
//! Carbonite capture, E is behaviour.

use crate::rosstalk::parser::*;

const FIXTURES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/rosstalk/companion-carbonite-fixtures.txt"
));

/// `"CLFB 0\r\n"` in the fixture file → the bytes on the wire.
fn unescape(quoted: &str) -> Vec<u8> {
    let inner = quoted
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or_else(|| panic!("fixture line not quoted: {quoted}"));
    let mut out = Vec::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.extend(c.to_string().as_bytes());
            continue;
        }
        match chars.next() {
            Some('r') => out.push(b'\r'),
            Some('n') => out.push(b'\n'),
            Some('t') => out.push(b'\t'),
            Some('\\') => out.push(b'\\'),
            Some('"') => out.push(b'"'),
            other => panic!("unknown escape {other:?} in {quoted}"),
        }
    }
    out
}

/// Every fixture line with its section tag, in file order.
fn fixture_lines() -> Vec<(char, Vec<u8>)> {
    let mut section = '?';
    let mut out = Vec::new();
    for line in FIXTURES.lines() {
        if let Some(rest) = line.strip_prefix("# [")
            && let Some(tag) = rest.chars().next()
            && rest[1..].starts_with(']')
        {
            section = tag;
        } else if line.starts_with('"') {
            out.push((section, unescape(line)));
        }
    }
    out
}

/// Run one wire string through the framer and parser.
fn parse_wire(bytes: &[u8]) -> Vec<Parsed> {
    let mut framer = Framer::new();
    framer
        .push(bytes)
        .into_iter()
        .map(|f| match f {
            Frame::Line(l) => parse(&l),
            Frame::Overlong => panic!("overlong fixture line"),
        })
        .collect()
}

fn cmd(c: Command) -> Parsed {
    Parsed::Command(c)
}
fn unknown(kind: UnknownKind, verb: &str) -> Parsed {
    Parsed::Unknown(Unknown {
        kind,
        verb: verb.into(),
    })
}

/// The expected parse of every fixture line (one terminator → one frame; a bare `"\r\n"` is
/// an empty line; a line without a terminator yields nothing).
fn expectations() -> Vec<(&'static str, Vec<Parsed>)> {
    use Command::*;
    vec![
        // [A] Companion v2.1.0
        ("CLRA\r\n", vec![cmd(Clra { alias: false })]),
        ("CLFB 0\r\n", vec![cmd(Clfb { fb: 0, layer: None })]),
        (
            "CLFB 0:1\r\n",
            vec![cmd(Clfb {
                fb: 0,
                layer: Some(1),
            })],
        ),
        ("SWAP\r\n", vec![unknown(UnknownKind::Verb, "SWAP")]),
        ("SWAP 0\r\n", vec![unknown(UnknownKind::Verb, "SWAP")]),
        (
            "SEQI 12:1\r\n",
            vec![cmd(Seqi {
                take_id: 12,
                layer: Some(1),
            })],
        ),
        (
            "TAKE 12:0:1\r\n",
            vec![cmd(Take {
                take_id: 12,
                fb: Some(0),
                layer: Some(1),
            })],
        ),
        ("DOWN\r\n", vec![cmd(Down)]),
        ("UP\r\n", vec![cmd(Up)]),
        (
            "CUE 12:0:1\r\n",
            vec![cmd(Cue {
                take_id: Some(12),
                fb: Some(0),
                layer: Some(1),
            })],
        ),
        ("UNCUEALL\r\n", vec![cmd(UncueAll)]),
        ("UNCUE 12\r\n", vec![cmd(Uncue { take_id: 12 })]),
        ("RESUME 0\r\n", vec![unknown(UnknownKind::Verb, "RESUME")]),
        ("RESUME 0:1\r\n", vec![unknown(UnknownKind::Verb, "RESUME")]),
        ("UPNEXT 12\r\n", vec![cmd(UpNext { take_id: 12 })]),
        ("FOCUS 12\r\n", vec![cmd(Focus { take_id: 12 })]),
        (
            "LAYEROFF 0:1\r\n",
            vec![cmd(LayerOff {
                fb: 0,
                from: 1,
                to: None,
            })],
        ),
        ("READ\r\n", vec![cmd(Read)]),
        ("NEXT\r\n", vec![cmd(Next)]),
        ("SEQO 12\r\n", vec![cmd(Seqo { take_id: 12 })]),
        ("GPI 00\r\n", vec![cmd(Gpi { n: 0, state: None })]),
        ("GPI 05\r\n", vec![cmd(Gpi { n: 5, state: None })]),
        ("GPI 09\r\n", vec![cmd(Gpi { n: 9, state: None })]),
        ("GPI 10\r\n", vec![cmd(Gpi { n: 10, state: None })]),
        ("GPI 64\r\n", vec![cmd(Gpi { n: 64, state: None })]),
        (
            "GPI 9999\r\n",
            vec![cmd(Gpi {
                n: 9999,
                state: None,
            })],
        ),
        (
            "CUE 0:0:0\r\n",
            vec![cmd(Cue {
                take_id: Some(0),
                fb: Some(0),
                layer: Some(0),
            })],
        ),
        (
            "TAKE 0:0:0\r\n",
            vec![cmd(Take {
                take_id: 0,
                fb: Some(0),
                layer: Some(0),
            })],
        ),
        (
            "SEQI 0:0\r\n",
            vec![cmd(Seqi {
                take_id: 0,
                layer: Some(0),
            })],
        ),
        (
            "TAKE 999999999:99:999\r\n",
            vec![cmd(Take {
                take_id: 999_999_999,
                fb: Some(99),
                layer: Some(999),
            })],
        ),
        (
            "CUE 12:99:-999\r\n",
            vec![cmd(Cue {
                take_id: Some(12),
                fb: Some(99),
                layer: Some(-999),
            })],
        ),
        (
            "LAYEROFF 0:-1\r\n",
            vec![cmd(LayerOff {
                fb: 0,
                from: -1,
                to: None,
            })],
        ),
        (
            "DATALINQKEY 0002:Names:John\r\n",
            vec![unknown(UnknownKind::Verb, "DATALINQKEY")],
        ),
        (
            "TEMPLATEDATA 0002:Text1:Visibility:0\r\n",
            vec![unknown(UnknownKind::Verb, "TEMPLATEDATA")],
        ),
        ("\r\n", vec![Parsed::Empty]),
        // [B] Companion v2.0.0
        ("CRLA\r\n", vec![cmd(Clra { alias: true })]),
        // [C] Carbonite (provisional formatting)
        ("NOOP\r\n", vec![Parsed::Noop]),
        (
            "CUE\r\n",
            vec![cmd(Cue {
                take_id: None,
                fb: None,
                layer: None,
            })],
        ),
        (
            "TAKE 5\r\n",
            vec![cmd(Take {
                take_id: 5,
                fb: None,
                layer: None,
            })],
        ),
        (
            "TAKE 5:0\r\n",
            vec![cmd(Take {
                take_id: 5,
                fb: Some(0),
                layer: None,
            })],
        ),
        (
            "TAKE 5:0:7\r\n",
            vec![cmd(Take {
                take_id: 5,
                fb: Some(0),
                layer: Some(7),
            })],
        ),
        (
            "CUE 5\r\n",
            vec![cmd(Cue {
                take_id: Some(5),
                fb: None,
                layer: None,
            })],
        ),
        (
            "CUE 5:0\r\n",
            vec![cmd(Cue {
                take_id: Some(5),
                fb: Some(0),
                layer: None,
            })],
        ),
        (
            "CUE 5:0:7\r\n",
            vec![cmd(Cue {
                take_id: Some(5),
                fb: Some(0),
                layer: Some(7),
            })],
        ),
        ("SEQO 5\r\n", vec![cmd(Seqo { take_id: 5 })]),
        ("FOCUS 5\r\n", vec![cmd(Focus { take_id: 5 })]),
        ("UPNEXT 5\r\n", vec![cmd(UpNext { take_id: 5 })]),
        ("GPI 5\r\n", vec![cmd(Gpi { n: 5, state: None })]),
        (
            "CLFB 0:2\r\n",
            vec![cmd(Clfb {
                fb: 0,
                layer: Some(2),
            })],
        ),
        (
            "LAYEROFF 0:2\r\n",
            vec![cmd(LayerOff {
                fb: 0,
                from: 2,
                to: None,
            })],
        ),
        ("RESUME 0:2\r\n", vec![unknown(UnknownKind::Verb, "RESUME")]),
        ("SWAP 0:2\r\n", vec![unknown(UnknownKind::Verb, "SWAP")]),
        (
            "SEQI 5:7\r\n",
            vec![cmd(Seqi {
                take_id: 5,
                layer: Some(7),
            })],
        ),
        ("CC 1:05\r\n", vec![unknown(UnknownKind::Verb, "CC")]),
        ("NEXT\r", vec![cmd(Next)]),
        ("NEXT\n", vec![cmd(Next)]),
        ("NEXT", vec![]),
        // [D] XPression reference examples
        ("CLFB 0000\r\n", vec![cmd(Clfb { fb: 0, layer: None })]),
        (
            "CLFB 0000:2\r\n",
            vec![cmd(Clfb {
                fb: 0,
                layer: Some(2),
            })],
        ),
        (
            "CUE 3:2:-5\r\n",
            vec![cmd(Cue {
                take_id: Some(3),
                fb: Some(2),
                layer: Some(-5),
            })],
        ),
        ("FOCUS 0005\r\n", vec![cmd(Focus { take_id: 5 })]),
        (
            "GPI 5:1\r\n",
            vec![cmd(Gpi {
                n: 5,
                state: Some(1),
            })],
        ),
        (
            "GPI 5:0\r\n",
            vec![cmd(Gpi {
                n: 5,
                state: Some(0),
            })],
        ),
        (
            "LAYEROFF 0000:2\r\n",
            vec![cmd(LayerOff {
                fb: 0,
                from: 2,
                to: None,
            })],
        ),
        (
            "LAYEROFF 0000:2:6\r\n",
            vec![cmd(LayerOff {
                fb: 0,
                from: 2,
                to: Some(6),
            })],
        ),
        (
            "RESUME 0000\r\n",
            vec![unknown(UnknownKind::Verb, "RESUME")],
        ),
        (
            "RESUME 0002\r\n",
            vec![unknown(UnknownKind::Verb, "RESUME")],
        ),
        (
            "RESUME 0000:2\r\n",
            vec![unknown(UnknownKind::Verb, "RESUME")],
        ),
        (
            "SEQI 0005:7\r\n",
            vec![cmd(Seqi {
                take_id: 5,
                layer: Some(7),
            })],
        ),
        ("SEQO 0005\r\n", vec![cmd(Seqo { take_id: 5 })]),
        (
            "TEMPLATEDATA 0002:Text1:John\r\n",
            vec![unknown(UnknownKind::Verb, "TEMPLATEDATA")],
        ),
        // [E] behaviour
        ("cue 12:0:1\r\n", vec![unknown(UnknownKind::Verb, "cue")]),
        ("noop\r\n", vec![Parsed::Noop]),
        (
            "CUE 12:0:1\r\nTAKE 13:0:1\r\n",
            vec![
                cmd(Cue {
                    take_id: Some(12),
                    fb: Some(0),
                    layer: Some(1),
                }),
                cmd(Take {
                    take_id: 13,
                    fb: Some(0),
                    layer: Some(1),
                }),
            ],
        ),
        ("TAKE 12:0:1 \r\n", vec![unknown(UnknownKind::Args, "TAKE")]),
        ("TAKE 1.5:0:1\r\n", vec![unknown(UnknownKind::Args, "TAKE")]),
        ("FOO 1\r\n", vec![unknown(UnknownKind::Verb, "FOO")]),
    ]
}

#[test]
fn every_fixture_line_parses_as_expected_and_every_expectation_is_a_fixture_line() {
    let table = expectations();
    let lines = fixture_lines();
    assert!(lines.len() > 80, "fixture file read: {} lines", lines.len());
    let mut seen = std::collections::BTreeSet::new();
    for (section, bytes) in &lines {
        let key = String::from_utf8_lossy(bytes).into_owned();
        let (_, want) = table
            .iter()
            .find(|(wire, _)| wire.as_bytes() == bytes.as_slice())
            .unwrap_or_else(|| panic!("no expectation for fixture line [{section}] {key:?}"));
        let parsed = parse_wire(bytes);
        assert_eq!(&parsed, want, "[{section}] {key:?}");
        // A command's logged verb is the word the client sent.
        for (p, line) in parsed
            .iter()
            .zip(key.split(['\r', '\n']).filter(|l| !l.is_empty()))
        {
            if let Parsed::Command(c) = p {
                assert_eq!(Some(c.verb()), line.split(' ').next(), "{key:?}");
            }
        }
        seen.insert(key);
    }
    for (wire, _) in &table {
        assert!(
            seen.contains(*wire),
            "expectation {wire:?} is not a fixture line"
        );
    }
}

#[test]
fn sections_a_b_d_are_hard_passes_only_the_documented_foreign_verbs_are_unknown() {
    // Every Companion/XPression line is understood, except the verbs noPlayout deliberately
    // leaves unknown (ADR 0127 §5): SWAP*, RESUME*, DATALINQKEY, TEMPLATEDATA, CC, CHAN*.
    let foreign = ["SWAP", "RESUME", "DATALINQKEY", "TEMPLATEDATA", "CC"];
    for (section, bytes) in fixture_lines() {
        if !matches!(section, 'A' | 'B' | 'D') {
            continue;
        }
        for parsed in parse_wire(&bytes) {
            match parsed {
                Parsed::Command(_) | Parsed::Noop | Parsed::Empty => {}
                Parsed::Unknown(u) => assert!(
                    u.kind == UnknownKind::Verb && foreign.contains(&u.verb.as_str()),
                    "[{section}] {:?} → {u:?}",
                    String::from_utf8_lossy(&bytes)
                ),
            }
        }
    }
}

#[test]
fn crlf_lf_and_cr_terminate_and_a_cr_lf_split_across_segments_is_one_terminator() {
    let mut f = Framer::new();
    assert_eq!(f.push(b"TA"), vec![]);
    assert_eq!(
        f.push(b"KE 12:0:1\r"),
        vec![Frame::Line(b"TAKE 12:0:1".to_vec())]
    );
    // The LF that completes the CRLF does not make an empty command.
    assert_eq!(f.push(b"\nNEXT\r\n"), vec![Frame::Line(b"NEXT".to_vec())]);
    assert_eq!(
        f.push(b"UP\nDOWN\rREAD\r\n\r\n"),
        vec![
            Frame::Line(b"UP".to_vec()),
            Frame::Line(b"DOWN".to_vec()),
            Frame::Line(b"READ".to_vec()),
            Frame::Line(b"".to_vec()),
        ]
    );
    // A CR then a non-LF byte: the CR was a terminator on its own.
    let mut f = Framer::new();
    assert_eq!(f.push(b"UP\r"), vec![Frame::Line(b"UP".to_vec())]);
    assert_eq!(f.push(b"DOWN\n"), vec![Frame::Line(b"DOWN".to_vec())]);
    // Bytes without a terminator are never a frame.
    let mut f = Framer::new();
    assert_eq!(f.push(b"NEXT"), vec![]);
    assert_eq!(f.push(b""), vec![]);
    assert_eq!(f.push(b"\r\n"), vec![Frame::Line(b"NEXT".to_vec())]);
}

#[test]
fn an_overlong_line_is_dropped_once_and_the_buffer_resyncs_at_the_next_terminator() {
    let mut f = Framer::new();
    let junk = vec![b'A'; MAX_LINE + 1];
    let frames = f.push(&junk);
    assert_eq!(frames, vec![Frame::Overlong]);
    // More of the same line: reported once, not again.
    assert_eq!(f.push(&junk), vec![]);
    assert_eq!(
        f.push(b"still junk\r\nNEXT\r\n"),
        vec![Frame::Line(b"NEXT".to_vec())]
    );
    // Exactly MAX_LINE bytes is a line.
    let mut f = Framer::new();
    let exact = vec![b'B'; MAX_LINE];
    assert_eq!(f.push(&exact), vec![]);
    assert_eq!(f.push(b"\n"), vec![Frame::Line(exact)]);
    // Fed one byte at a time, the overlong report still comes once.
    let mut f = Framer::new();
    let mut reports = 0;
    for b in junk.iter().chain(b"\r\nUP\r\n") {
        for frame in f.push(&[*b]) {
            match frame {
                Frame::Overlong => reports += 1,
                Frame::Line(l) => assert_eq!(l, b"UP"),
            }
        }
    }
    assert_eq!(reports, 1);
}

#[test]
fn verbs_are_case_sensitive_except_the_keepalive_and_non_ascii_lines_are_unknown() {
    assert_eq!(parse(b"NOOP"), Parsed::Noop);
    assert_eq!(parse(b"noop"), Parsed::Noop);
    assert_eq!(parse(b"Noop"), unknown(UnknownKind::Verb, "Noop"));
    assert_eq!(parse(b"NOOP 1"), unknown(UnknownKind::Args, "NOOP"));
    assert_eq!(parse(b"take 1"), unknown(UnknownKind::Verb, "take"));
    assert_eq!(parse(b"Take 1"), unknown(UnknownKind::Verb, "Take"));
    assert_eq!(parse(b"TAKE \xff"), unknown(UnknownKind::NotAscii, "TAKE"));
    assert_eq!(parse(b"\xff\xfe"), unknown(UnknownKind::NotAscii, ""));
    assert_eq!(
        parse("CUE 1:0:é".as_bytes()),
        unknown(UnknownKind::NotAscii, "CUE")
    );
    assert_eq!(parse(b""), Parsed::Empty);
    assert_eq!(parse(b" "), unknown(UnknownKind::Verb, ""));
}

#[test]
fn numbers_are_base_ten_with_padding_negative_layers_and_values_beyond_u32() {
    use Command::*;
    assert_eq!(parse(b"FOCUS 0010"), cmd(Focus { take_id: 10 }));
    assert_eq!(
        parse(b"GPI 0777"),
        cmd(Gpi {
            n: 777,
            state: None
        })
    );
    assert_eq!(
        parse(b"CLFB 0000:0002"),
        cmd(Clfb {
            fb: 0,
            layer: Some(2)
        })
    );
    assert_eq!(
        parse(b"CUE 1:0:-0005"),
        cmd(Cue {
            take_id: Some(1),
            fb: Some(0),
            layer: Some(-5),
        })
    );
    assert_eq!(
        parse(b"LAYEROFF 1:-999:999"),
        cmd(LayerOff {
            fb: 1,
            from: -999,
            to: Some(999),
        })
    );
    // Above u32 still parses (the executor answers "No item N in this show").
    assert_eq!(
        parse(b"TAKE 4294967296"),
        cmd(Take {
            take_id: 4_294_967_296,
            fb: None,
            layer: None,
        })
    );
    // Absurdly long digit strings saturate rather than wrap or fail.
    assert_eq!(
        parse(b"SEQO 99999999999999999999999"),
        cmd(Seqo { take_id: u64::MAX })
    );
    assert_eq!(
        parse(b"CUE 1:0:-99999999999999999999999"),
        cmd(Cue {
            take_id: Some(1),
            fb: Some(0),
            layer: Some(i64::MIN),
        })
    );
}

#[test]
fn malformed_arguments_are_unknown_args_never_a_command() {
    for line in [
        "TAKE",
        "TAKE ",
        "TAKE 12:0:1 ",
        "TAKE  12",
        "TAKE 1.5:0:1",
        "TAKE 1:2:3:4",
        "TAKE -1",
        "TAKE +1",
        "TAKE :",
        "TAKE 1:",
        "TAKE :1",
        "TAKE 1::2",
        "TAKE 1:-0:1",
        "TAKE 1:0:-",
        "TAKE 1:0:--1",
        "TAKE 1:0:1-",
        "TAKE a",
        "TAKE 1\t",
        "CUE 1:2:3:4",
        "CUE ",
        "SEQI",
        "SEQI 1:2:3",
        "SEQO",
        "SEQO 1:2",
        "FOCUS",
        "FOCUS 1:2",
        "UPNEXT 1:2",
        "UNCUE",
        "UNCUE 1:2",
        "UNCUEALL 1",
        "CLFB",
        "CLFB 0:1:2",
        "CLFB -1",
        "LAYEROFF",
        "LAYEROFF 0",
        "LAYEROFF 0:1:2:3",
        "CLRA 1",
        "CRLA 0",
        "GPI",
        "GPI 1:2:3",
        "GPI -1",
        "READ 1",
        "NEXT ",
        "UP 1",
        "DOWN 0",
    ] {
        let verb = line.split(' ').next().unwrap();
        assert_eq!(
            parse(line.as_bytes()),
            unknown(UnknownKind::Args, verb),
            "{line:?}"
        );
    }
    // Unknown verbs keep their (sanitised, bounded) spelling for the log.
    assert_eq!(parse(b"CHANNEXT 1"), unknown(UnknownKind::Verb, "CHANNEXT"));
    let long = format!("{} 1", "X".repeat(100));
    let Parsed::Unknown(u) = parse(long.as_bytes()) else {
        panic!("not unknown");
    };
    assert_eq!(u.kind, UnknownKind::Verb);
    assert_eq!(u.verb.len(), 32);
}
