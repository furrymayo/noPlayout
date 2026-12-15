use super::*;
use crate::designed::{EmbeddingSource, EmbeddingVerdict, FontEmbedding, LicenceVerdict};
use crate::editor::testing::{
    PLAYABLE_RUNTIME, example_asset, example_document, solid_png, temp_dir,
};

fn sources<'a>(
    document: &'a Document,
    runtime: &'a RuntimeArtifact,
    thumbnail: &'a [u8],
    asset: &'a dyn Fn(&str) -> Option<Vec<u8>>,
    font: &'a dyn Fn(&str) -> Option<ResolvedFont>,
    allow_font_fallback: bool,
) -> Sources<'a> {
    Sources {
        document,
        revision: 1,
        runtime,
        thumbnail_png: thumbnail,
        asset,
        font,
        allow_font_fallback,
    }
}
fn example_asset_by_hash(hash: &str) -> Option<Vec<u8>> {
    (hash == "9f2d716007711a324942a2702010d33b6c986b3c6614deb09963b99476e8e7e3").then(example_asset)
}
fn no_font(_: &str) -> Option<ResolvedFont> {
    None
}

#[test]
fn transient_inventory_needs_no_thumbnail_or_publication_and_keeps_the_export_module() {
    let document = example_document();
    let runtime = RuntimeArtifact::from_code(PLAYABLE_RUNTIME);
    let thumbnail = solid_png(1920, 1080, [10, 20, 30]);
    let exported = build(&sources(
        &document,
        &runtime,
        &thumbnail,
        &example_asset_by_hash,
        &no_font,
        false,
    ))
    .unwrap();
    let mut input = sources(
        &document,
        &runtime,
        &[],
        &example_asset_by_hash,
        &no_font,
        false,
    );
    input.revision = 0;
    let draft = build_preview(&input).unwrap();
    assert_eq!(draft.files[MAIN_FILE], exported.files[MAIN_FILE]);
    assert_eq!(draft.files[DOCUMENT_FILE], exported.files[DOCUMENT_FILE]);
    assert!(!draft.files.contains_key(THUMBNAIL_FILE));
    assert_eq!(draft.manifest["thumbnails"], json!([]));
    assert_eq!(draft.checklist.thumbnail_rendered, ChecklistStatus::Pending);
    assert!(!String::from_utf8_lossy(&draft.files[DOCUMENT_FILE]).contains("referenceImage"));
}

#[test]
fn transient_inventory_enforces_total_bytes_during_collection() {
    let document = example_document();
    let runtime = RuntimeArtifact::from_code(PLAYABLE_RUNTIME);
    let calls = std::cell::Cell::new(0usize);
    let resolve = |hash: &str| {
        calls.set(calls.get() + 1);
        example_asset_by_hash(hash)
    };
    let input = sources(&document, &runtime, &[], &resolve, &no_font, false);
    let error = build_inner(&input, Some(1)).unwrap_err();
    assert!(
        error
            .issues
            .iter()
            .any(|issue| issue.reason_code == "previewInventoryFull")
    );
    assert_eq!(
        calls.get(),
        1,
        "stop at the first entry exceeding the bound"
    );
}

#[test]
fn example_document_builds_the_default_inventory_and_publishes_through_the_library() {
    let document = example_document();
    let runtime = RuntimeArtifact::from_code(PLAYABLE_RUNTIME);
    let thumbnail = solid_png(1920, 1080, [10, 20, 30]);
    let built = build(&sources(
        &document,
        &runtime,
        &thumbnail,
        &example_asset_by_hash,
        &no_font,
        false,
    ))
    .unwrap();
    assert_eq!(
        built.files.keys().cloned().collect::<Vec<_>>(),
        vec![
            "assets/9f2d716007711a324942a2702010d33b6c986b3c6614deb09963b99476e8e7e3.png",
            "fonts/2d797dd8b35dcb3413e1af9d7052b3f4f8c341a147cdcb01f4f06af80db53289.LICENSE.txt",
            "fonts/2d797dd8b35dcb3413e1af9d7052b3f4f8c341a147cdcb01f4f06af80db53289.woff2",
            "graphic.mjs",
            "manifest.ograf.json",
            "noplayout.designed.json",
            "thumbnail.png",
        ]
    );
    assert_eq!(built.checklist.font_embedding, ChecklistStatus::Pass);
    assert_eq!(
        built.checklist.no_external_dependencies,
        ChecklistStatus::Pass
    );
    assert_eq!(built.checklist.thumbnail_rendered, ChecklistStatus::Pass);
    assert!(built.issues.is_empty());
    // The sidecar is the sanitized playback document: no editor state, no reference image.
    let sidecar = std::str::from_utf8(&built.files[DOCUMENT_FILE]).unwrap();
    assert!(!sidecar.contains("referenceImage") && !sidecar.contains("\"editor\""));
    assert!(
        !sidecar.contains(&"d".repeat(64)),
        "reference bytes/hash never exported"
    );
    assert_eq!(built.document_hash, hex_sha256(sidecar.as_bytes()));
    // graphic.mjs = runtime bytes + the one default export carrying the same hash.
    let module = std::str::from_utf8(&built.files[MAIN_FILE]).unwrap();
    assert!(module.starts_with(PLAYABLE_RUNTIME));
    assert!(module.contains(&built.document_hash));
    // Manifest facts (ADR 0147 §2): GDD schema is the contract projection, scalar top-level keys.
    let m = &built.manifest;
    assert_eq!(m["$schema"], MANIFEST_SCHEMA);
    assert_eq!(m["id"], document.id);
    assert_eq!(m["version"], "0000000001");
    assert_eq!(m["main"], "graphic.mjs");
    assert_eq!(m["supportsRealTime"], true);
    assert_eq!(m["supportsNonRealTime"], false);
    assert_eq!(m["stepCount"], 2);
    assert_eq!(m["schema"], document.gdd_schema());
    assert_eq!(m["schema"]["properties"]["elapsed"]["type"], "number");
    assert_eq!(
        m["schema"]["properties"]["accent"]["gddType"],
        "color-rrggbb"
    );
    assert_eq!(m["schema"]["properties"]["names"]["type"], "array");
    assert_eq!(m["customActions"].as_array().unwrap().len(), 2);
    assert_eq!(
        m["actionDurations"][0],
        json!({"type": "playAction", "duration": 500.0})
    );
    assert_eq!(m["v_noplayout"], json!({"recovery": "checkpoint"}));
    assert_eq!(m[DESIGNED_MARKER]["documentHash"], built.document_hash);
    assert_eq!(m["thumbnails"][0]["resolution"]["width"], 1920);
    // Publish through the library: the official vendored schema validator decides validity.
    let root = temp_dir("package");
    let library = Library::open(root.join("library")).unwrap();
    let version = publish(&built, &root.join("staging"), &library).unwrap();
    assert_eq!(version.manifest["id"], document.id);
    assert!(
        std::fs::read_dir(root.join("staging"))
            .unwrap()
            .next()
            .is_none(),
        "staging cleaned"
    );
    let listed = library.graphics().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].manifest_id, document.id);
    // Inventory from the sidecar equals what was built; the ZIP is deterministic.
    let inventory = inventory(&library, &version).unwrap().unwrap();
    assert_eq!(inventory, built.files.keys().cloned().collect::<Vec<_>>());
    let zip_a = zip_version(&library, &version).unwrap();
    let zip_b = zip_version(&library, &version).unwrap();
    assert_eq!(zip_a, zip_b);
    // The ZIP reimports as the same version (own export round trip, byte-identical content).
    let zip_path = root.join("export.zip");
    std::fs::write(&zip_path, &zip_a).unwrap();
    let again = library.import_zip(&zip_path).unwrap();
    assert_eq!(again.content_hash, version.content_hash);
    // Publishing the identical build again is the same immutable version.
    let same = publish(&built, &root.join("staging"), &library).unwrap();
    assert_eq!(same.content_hash, version.content_hash);
}

#[test]
fn stub_or_missing_runtime_refuses_export() {
    let document = example_document();
    let thumbnail = solid_png(1920, 1080, [0, 0, 0]);
    for code in [
        "UNAVAILABLE: Designed runtime artifact missing or stale\n",
        "function createDesignedRuntime(){throw new Error('TODO(M5-R)')}\nexport { createDesignedRuntime };",
    ] {
        let runtime = RuntimeArtifact::from_code(code);
        let error = build(&sources(
            &document,
            &runtime,
            &thumbnail,
            &example_asset_by_hash,
            &no_font,
            true,
        ))
        .err()
        .unwrap();
        assert_eq!(error.issues[0].reason_code, "runtimeUnavailable");
        assert_eq!(error.issues[0].reason, wording::RUNTIME_UNAVAILABLE);
        assert_eq!(error.checklist.manifest_valid, ChecklistStatus::Fail);
    }
    // Revision 0 (a private draft) is never exported.
    let runtime = RuntimeArtifact::from_code(PLAYABLE_RUNTIME);
    let mut draft = sources(
        &document,
        &runtime,
        &thumbnail,
        &example_asset_by_hash,
        &no_font,
        true,
    );
    draft.revision = 0;
    assert_eq!(
        build(&draft).err().unwrap().issues[0].reason_code,
        "documentInvalid"
    );
    assert_eq!(
        build(&draft).unwrap_err().issues[0].reason,
        "noPlayout couldn't package this graphic (its final check failed). Copy the report and send it to whoever looks after noPlayout."
    );
    assert_eq!(wording::MANIFEST_VALID, "Manifest valid against OGraf v1");
}

#[test]
fn thumbnail_must_be_a_full_raster_png_and_assets_must_match_their_hash() {
    let document = example_document();
    let runtime = RuntimeArtifact::from_code(PLAYABLE_RUNTIME);
    let small = solid_png(480, 270, [0, 0, 0]);
    let error = build(&sources(
        &document,
        &runtime,
        &small,
        &example_asset_by_hash,
        &no_font,
        true,
    ))
    .err()
    .unwrap();
    assert_eq!(error.issues[0].reason_code, "thumbnailInvalid");
    assert_eq!(error.checklist.thumbnail_rendered, ChecklistStatus::Fail);
    let error = build(&sources(
        &document,
        &runtime,
        b"not a png",
        &example_asset_by_hash,
        &no_font,
        true,
    ))
    .err()
    .unwrap();
    assert_eq!(error.issues[0].reason_code, "thumbnailInvalid");
    let full = solid_png(1920, 1080, [0, 0, 0]);
    let error = build(&sources(
        &document,
        &runtime,
        &full,
        &|_| None,
        &no_font,
        true,
    ))
    .err()
    .unwrap();
    assert_eq!(error.issues[0].reason_code, "assetMissing");
    let wrong = |_: &str| Some(b"wrong bytes".to_vec());
    let error = build(&sources(&document, &runtime, &full, &wrong, &no_font, true))
        .err()
        .unwrap();
    assert_eq!(error.issues[0].reason_code, "assetMismatch");
}

#[test]
fn unknown_or_forbidden_font_falls_back_to_the_licensed_bundled_font_only_when_allowed() {
    let mut document = example_document();
    // Point every text/clock element at a font the engine has never seen.
    let stranger = "ab".repeat(32);
    for element in &mut document.elements {
        let style = match element {
            Element::Text(e) => &mut e.properties.style,
            Element::Clock(e) => &mut e.properties.style,
            _ => continue,
        };
        style.font.hash = stranger.clone();
        style.font.family = "Example Sans".into();
    }
    document.fonts[0].hash = stranger.clone();
    document.fonts[0].family = "Example Sans".into();
    document.fonts[0].media_type = crate::designed::FontMediaType::Ttf;
    document.fonts[0].extension = crate::designed::FontExtension::Ttf;
    document.validate().unwrap();
    let runtime = RuntimeArtifact::from_code(PLAYABLE_RUNTIME);
    let thumbnail = solid_png(1920, 1080, [0, 0, 0]);
    // Not allowed: the export stops with the exact UI.md §3.4 warning as its reason.
    let error = build(&sources(
        &document,
        &runtime,
        &thumbnail,
        &example_asset_by_hash,
        &no_font,
        false,
    ))
    .err()
    .unwrap();
    assert_eq!(error.checklist.font_embedding, ChecklistStatus::Fail);
    assert_eq!(
        error.issues[0].reason,
        "Font \"Example Sans\" can't be embedded (licence forbids it). The package will use a fallback font on other systems."
    );
    // Allowed: Barlow SemiBold (reviewed) replaces it everywhere, with its OFL notice.
    let built = build(&sources(
        &document,
        &runtime,
        &thumbnail,
        &example_asset_by_hash,
        &no_font,
        true,
    ))
    .unwrap();
    assert_eq!(built.checklist.font_embedding, ChecklistStatus::Warning);
    assert_eq!(built.issues.len(), 1);
    assert!(
        built
            .files
            .contains_key(&format!("fonts/{}.woff2", fonts::FALLBACK_HASH))
    );
    assert!(
        built
            .files
            .contains_key(&format!("fonts/{}.LICENSE.txt", fonts::FALLBACK_HASH))
    );
    assert!(!built.files.keys().any(|k| k.contains(&stranger)));
    let sidecar: Document = serde_json::from_slice(&built.files[DOCUMENT_FILE]).unwrap();
    assert_eq!(sidecar.fonts.len(), 1);
    assert_eq!(sidecar.fonts[0].hash, fonts::FALLBACK_HASH);
    assert_eq!(sidecar.fonts[0].embedding.source, EmbeddingSource::Reviewed);
    for element in &sidecar.elements {
        if let Element::Text(e) = element {
            assert_eq!(e.properties.style.font.hash, fonts::FALLBACK_HASH);
            assert_eq!(e.properties.style.font.family, "Barlow");
        }
    }
    // A forbidden imported font (restricted fsType) is treated the same as unknown.
    let forbidden = |hash: &str| {
        (hash == stranger).then(|| ResolvedFont {
            record: FontRecord {
                hash: stranger.clone(),
                family: "Example Sans".into(),
                style: crate::designed::FontStyle::Normal,
                weight: 400,
                media_type: crate::designed::FontMediaType::Ttf,
                extension: crate::designed::FontExtension::Ttf,
                licence_hash: None,
                embedding: FontEmbedding {
                    verdict: EmbeddingVerdict::Forbidden,
                    fs_type: Some(2),
                    source: EmbeddingSource::Sfnt,
                    licence: LicenceVerdict::Unknown,
                    reason: "fsType restricted licence embedding".into(),
                },
            },
            bytes: b"irrelevant".to_vec(),
            licence: None,
        })
    };
    let error = build(&sources(
        &document,
        &runtime,
        &thumbnail,
        &example_asset_by_hash,
        &forbidden,
        false,
    ))
    .err()
    .unwrap();
    assert_eq!(
        error.issues[0].technical.as_deref(),
        Some("fsType restricted licence embedding")
    );
}

#[test]
fn external_dependency_scan_fails_closed_with_negative_controls() {
    let document = example_document();
    let thumbnail = solid_png(1920, 1080, [0, 0, 0]);
    let cases: [(&str, &str); 7] = [
        ("import \"https://cdn.example/x.mjs\";\n", "module import"),
        ("const m = await import('./other.mjs');\n", "module import"),
        ("export * from \"./x.mjs\";\n", "module re-export"),
        ("fetch(\"https://example.test/data\");\n", "fetch call"),
        (
            "const u = '//cdn.example/font.woff2';\n",
            "protocol-relative URL",
        ),
        ("const u = \"file:///etc/passwd\";\n", "file URL"),
        ("//# sourceMappingURL=runtime.mjs.map\n", "source map URL"),
    ];
    for (snippet, what) in cases {
        let runtime = RuntimeArtifact::from_code(&format!("{PLAYABLE_RUNTIME}{snippet}"));
        assert!(runtime.is_playable());
        let error = build(&sources(
            &document,
            &runtime,
            &thumbnail,
            &example_asset_by_hash,
            &no_font,
            true,
        ))
        .err()
        .unwrap_or_else(|| panic!("{what} must be refused"));
        assert_eq!(
            error.checklist.no_external_dependencies,
            ChecklistStatus::Fail
        );
        assert!(
            error
                .issues
                .iter()
                .any(|i| i.reason_code == "externalDependency"
                    && i.technical
                        .as_deref()
                        .is_some_and(|t| t.starts_with("graphic.mjs:") && t.contains(what))),
            "{what}: {:?}",
            error.issues
        );
    }
    // Controls that must pass: prose mentioning a URL, import.meta, comments with //.
    let fine = format!(
        "{PLAYABLE_RUNTIME}// a comment, not a reference\nconst note = 'see https://ograf.ebu.io in the docs';\nconst base = import.meta.url;\nconst importer = 1;\n"
    );
    let runtime = RuntimeArtifact::from_code(&fine);
    build(&sources(
        &document,
        &runtime,
        &thumbnail,
        &example_asset_by_hash,
        &no_font,
        true,
    ))
    .unwrap();
    // Non-JS inventory controls: a CSS/HTML file with an outside reference is refused too.
    let mut files = BTreeMap::new();
    files.insert(
        "style.css".to_string(),
        b"@font-face { src: url(https://fonts.example/a.woff2); }".to_vec(),
    );
    files.insert(
        "page.html".to_string(),
        b"<img src=\"//cdn.example/x.png\">".to_vec(),
    );
    files.insert(
        "ok.css".to_string(),
        b"body { background: url(./bg.png); }".to_vec(),
    );
    files.insert("manifest.ograf.json".to_string(), serde_json::to_vec(&json!({"$schema": MANIFEST_SCHEMA, "main": "../x.mjs", "thumbnails": [{"file": "https://x/y.png"}]})).unwrap());
    let issues = scan_external(&files);
    let technical: Vec<&str> = issues
        .iter()
        .filter_map(|i| i.technical.as_deref())
        .collect();
    assert!(
        technical
            .iter()
            .any(|t| t.starts_with("style.css:1") && t.contains("https URL"))
    );
    assert!(
        technical
            .iter()
            .any(|t| t.starts_with("page.html:1") && t.contains("protocol-relative"))
    );
    assert!(
        technical
            .iter()
            .any(|t| t.contains("/main: reference outside"))
    );
    assert!(
        technical
            .iter()
            .any(|t| t.contains("/thumbnails/0/file: reference outside"))
    );
    assert!(!technical.iter().any(|t| t.starts_with("ok.css")));
}
