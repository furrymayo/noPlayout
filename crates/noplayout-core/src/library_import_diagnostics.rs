//! Structured diagnostics from the one official offline manifest validator.
use super::*;
use crate::designed::api::Issue;
const MAX_ISSUES: usize = 256;
const MAX_SCHEMAS: usize = 256;
const IMPORT_SCHEMA: &str = "The manifest doesn't follow OGraf v1 here. Details shows where.";
const IMPORT_REFERENCE: &str = "The manifest refers to a schema file that isn't in the package (it's online or in another folder). noPlayout works offline, so every file it needs must be inside the package. Details shows which one.";
fn expected_type(kind: &str) -> String {
    let plain = match kind {
        "string" => "text",
        "number" => "a number",
        "integer" => "a whole number",
        "boolean" => "true or false",
        "array" => "a list",
        "object" => "a group of settings",
        "null" => "empty",
        _ => return IMPORT_SCHEMA.into(),
    };
    format!("A manifest setting has the wrong type: it must be {plain}. Details shows which one.")
}
// Reuse the existing offline-reference rule, adding only location collection here.
fn reference_issues(
    value: &Value,
    manifest_root: bool,
    pointer: &str,
    path: &str,
    issues: &mut Vec<Issue>,
) {
    if issues.len() > MAX_ISSUES {
        return;
    }
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                let at = format!("{pointer}/{}", key.replace('~', "~0").replace('/', "~1"));
                if matches!(
                    key.as_str(),
                    "$ref" | "$dynamicRef" | "$recursiveRef" | "$schema"
                ) && check_references(&serde_json::json!({key:value}), manifest_root).is_err()
                {
                    issues.push(issue(
                        "offlineReference",
                        IMPORT_REFERENCE,
                        path,
                        Some(at.clone()),
                    ));
                }
                if issues.len() > MAX_ISSUES {
                    break;
                }
                reference_issues(value, false, &at, path, issues);
            }
        }
        Value::Array(values) => {
            for (index, value) in values.iter().enumerate() {
                reference_issues(value, false, &format!("{pointer}/{index}"), path, issues);
                if issues.len() > MAX_ISSUES {
                    break;
                }
            }
        }
        _ => {}
    }
}
#[derive(Debug)]
pub(crate) struct ImportIssues(pub Vec<Issue>);
impl std::fmt::Display for ImportIssues {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(issue) = self.0.first() {
            write!(
                f,
                "manifest {}: {}",
                issue.schema_path.as_deref().unwrap_or(&issue.r#where),
                issue.reason
            )
        } else {
            f.write_str("manifest validation failed")
        }
    }
}
impl std::error::Error for ImportIssues {}
fn issue(code: &str, reason: impl Into<String>, file: &str, pointer: Option<String>) -> Issue {
    Issue {
        reason_code: code.into(),
        reason: reason.into(),
        r#where: file.into(),
        technical: None,
        schema_path: pointer,
    }
}
pub(super) fn validate(root: &Path, path: &str, manifest: &Value) -> Result<()> {
    let schema: Value = serde_json::from_str(SCHEMAS[0].1)?;
    let validator = jsonschema::options()
        .with_retriever(OfflineSchemas { package: None })
        .build(&schema)
        .map_err(|e| anyhow::anyhow!("vendored manifest schema: {e}"))?;
    let mut issues = Vec::new();
    for error in validator.iter_errors(manifest).take(MAX_ISSUES + 1) {
        use jsonschema::error::{TypeKind, ValidationErrorKind};
        let reason = match error.kind() {
            ValidationErrorKind::Type {
                kind: TypeKind::Single(kind),
            } => expected_type(&kind.to_string()),
            ValidationErrorKind::Required { .. } => {
                "A required manifest setting is missing. Details shows which one.".into()
            }
            _ => IMPORT_SCHEMA.into(),
        };
        let mut pointer = error.instance_path().to_string();
        if let ValidationErrorKind::Required { property } = error.kind()
            && let Some(property) = property.as_str()
        {
            pointer.push('/');
            pointer.push_str(&property.replace('~', "~0").replace('/', "~1"));
        }
        issues.push(issue("manifestSchema", reason, path, Some(pointer)));
    }
    if manifest["supportsRealTime"] == false {
        issues.push(issue(
            "realTimeUnsupported",
            "This graphic is marked as not for live playout. noPlayout only plays graphics live.",
            path,
            Some("/supportsRealTime".into()),
        ));
    }
    reference_issues(manifest, true, "", path, &mut issues);
    if let Some(main) = manifest["main"].as_str() {
        let present = safe_relative(main).and_then(|main| {
            let parent = Path::new(path).parent().context("manifest has no parent")?;
            contained_file(
                root,
                &parent.join(main).to_string_lossy().replace('\\', "/"),
            )
        });
        if present.is_err() {
            issues.push(issue(
                "mainMissing",
                "The graphic's main file (main module) is missing, or is outside the package.",
                path,
                Some("/main".into()),
            ));
        }
    }
    let mut schemas = Vec::new();
    if let Some(schema) = manifest.get("schema") {
        schemas.push(("/schema".into(), schema));
    }
    if let Some(actions) = manifest["customActions"].as_array() {
        if actions.len() > MAX_SCHEMAS {
            issues.push(issue(
                "schemaLimit",
                format!("The graphic has more than {MAX_SCHEMAS} custom actions. noPlayout accepts up to {MAX_SCHEMAS}."),
                path,
                Some("/customActions".into()),
            ));
        }
        for (index, action) in actions.iter().take(MAX_SCHEMAS).enumerate() {
            if let Some(schema) = action.get("schema").filter(|s| !s.is_null()) {
                schemas.push((format!("/customActions/{index}/schema"), schema));
            }
        }
    }
    for (pointer, schema) in schemas {
        if compile_package_schema(root, path, schema).is_err() {
            issues.push(issue(
                "dataSchemaInvalid",
                "A data schema (the description of the graphic's fields or of an action's inputs) isn't valid, or refers to something that isn't in the package. Details shows which one.",
                path,
                Some(pointer),
            ));
        }
    }
    issues.sort_by(|a, b| {
        (&a.r#where, &a.schema_path, &a.reason_code).cmp(&(
            &b.r#where,
            &b.schema_path,
            &b.reason_code,
        ))
    });
    if issues.len() > MAX_ISSUES {
        issues.truncate(MAX_ISSUES - 1);
        issues.push(issue(
            "issuesTruncated",
            format!("Only the first {} problems are listed. Fix these, then import again to see the rest.", MAX_ISSUES - 1),
            path,
            None,
        ));
    }
    if issues.is_empty() {
        Ok(())
    } else {
        Err(ImportIssues(issues).into())
    }
}

#[cfg(test)]
mod uf_tests {
    use super::*;
    fn diagnostics(manifest: Value) -> Vec<Issue> {
        let error = validate(Path::new("."), "manifest.ograf.json", &manifest).unwrap_err();
        error.downcast::<ImportIssues>().unwrap().0
    }
    #[test]
    fn uf_n3_offline_references_carry_escaped_pointers_without_values() {
        let issues = diagnostics(
            serde_json::json!({"schema":{"properties":{"a~/b":{"$ref":"../private-schema"}},"allOf":[{"$dynamicRef":"../other-schema"}]}}),
        );
        let refs: Vec<_> = issues
            .iter()
            .filter(|i| i.reason_code == "offlineReference")
            .collect();
        assert_eq!(refs.len(), 2);
        assert_eq!(
            refs[0].schema_path.as_deref(),
            Some("/schema/allOf/0/$dynamicRef")
        );
        assert_eq!(
            refs[1].schema_path.as_deref(),
            Some("/schema/properties/a~0~1b/$ref")
        );
        assert!(refs.iter().all(|i| i.reason == "The manifest refers to a schema file that isn't in the package (it's online or in another folder). noPlayout works offline, so every file it needs must be inside the package. Details shows which one."));
        assert!(
            !serde_json::to_string(&issues)
                .unwrap()
                .contains("private-schema")
        );
    }
    #[test]
    fn uf_schema_type_required_root_and_realtime_words_are_exact() {
        let issues =
            diagnostics(serde_json::json!({"stepCount":"private-value","supportsRealTime":false}));
        assert!(issues.iter().any(|i| i.schema_path.as_deref() == Some("/stepCount") && i.reason == "A manifest setting has the wrong type: it must be a number. Details shows which one."));
        assert!(issues.iter().any(
            |i| i.reason == "A required manifest setting is missing. Details shows which one."
        ));
        assert!(issues.iter().any(|i| i.reason == "This graphic is marked as not for live playout. noPlayout only plays graphics live."));
        assert!(
            !serde_json::to_string(&issues)
                .unwrap()
                .contains("private-value")
        );
        let root = diagnostics(serde_json::json!(42));
        assert!(root.iter().any(|i| i.schema_path.as_deref()==Some("") && i.reason == "A manifest setting has the wrong type: it must be a group of settings. Details shows which one."));
    }
    #[test]
    fn uf_primitive_types_use_plain_words_and_unknown_types_use_schema_reason() {
        for (kind, plain) in [
            ("string", "text"),
            ("number", "a number"),
            ("integer", "a whole number"),
            ("boolean", "true or false"),
            ("array", "a list"),
            ("object", "a group of settings"),
            ("null", "empty"),
        ] {
            assert_eq!(
                expected_type(kind),
                format!(
                    "A manifest setting has the wrong type: it must be {plain}. Details shows which one."
                )
            );
        }
        assert_eq!(expected_type("unknown"), IMPORT_SCHEMA);
    }
    #[test]
    fn uf_main_data_schema_and_generic_schema_reasons_are_exact() {
        let issues = diagnostics(
            serde_json::json!({"main":"absent.mjs","schema":{"type":"not-a-type"},"stepCount":-2}),
        );
        assert!(issues.iter().any(|i| i.reason
            == "The graphic's main file (main module) is missing, or is outside the package."));
        assert!(issues.iter().any(|i| i.reason=="A data schema (the description of the graphic's fields or of an action's inputs) isn't valid, or refers to something that isn't in the package. Details shows which one."));
        assert!(issues.iter().any(|i| i.reason == IMPORT_SCHEMA));
    }
    #[test]
    fn uf_issue_budget_and_action_limit_explain_the_actual_caps() {
        let actions = vec![serde_json::json!({"name":42,"schema":42}); 300];
        let issues = diagnostics(serde_json::json!({"customActions":actions}));
        assert_eq!(issues.len(), MAX_ISSUES);
        assert_eq!(
            issues.last().unwrap().reason,
            "Only the first 255 problems are listed. Fix these, then import again to see the rest."
        );
        let issues = diagnostics(
            serde_json::json!({"customActions":vec![serde_json::json!({"name":"Action"});257]}),
        );
        assert!(issues.iter().any(|i| i.reason
            == "The graphic has more than 256 custom actions. noPlayout accepts up to 256."));
    }
}
