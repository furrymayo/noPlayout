//! Structured diagnostics from the one official offline manifest validator.
use super::*;
use crate::designed::api::Issue;
const MAX_ISSUES: usize = 256;
const MAX_SCHEMAS: usize = 256;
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
        // WORDING_NEEDED: importExpectedType / importRequired / importSchema. Never echo values.
        let reason = match error.kind() {
            ValidationErrorKind::Type {
                kind: TypeKind::Single(kind),
            } => format!("Expected {kind}."),
            ValidationErrorKind::Required { .. } => "A required setting is missing.".into(),
            _ => "The package settings are invalid.".into(),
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
        // WORDING_NEEDED: importRealtime.
        issues.push(issue(
            "realTimeUnsupported",
            "The graphic does not support real-time playout.",
            path,
            Some("/supportsRealTime".into()),
        ));
    }
    if check_references(manifest, true).is_err() {
        // WORDING_NEEDED: importReference.
        issues.push(issue(
            "offlineReference",
            "A file reference is not available inside the package.",
            path,
            None,
        ));
    }
    if let Some(main) = manifest["main"].as_str() {
        let present = safe_relative(main).and_then(|main| {
            let parent = Path::new(path).parent().context("manifest has no parent")?;
            contained_file(
                root,
                &parent.join(main).to_string_lossy().replace('\\', "/"),
            )
        });
        if present.is_err() {
            // WORDING_NEEDED: importMain.
            issues.push(issue(
                "mainMissing",
                "The main module is missing or outside the package.",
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
            // WORDING_NEEDED: importSchemaLimit. Reject rather than partially validating.
            issues.push(issue(
                "schemaLimit",
                "The package contains too many data schemas.",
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
            // WORDING_NEEDED: importDataSchema.
            issues.push(issue(
                "dataSchemaInvalid",
                "The data schema is invalid or is not available offline.",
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
        // WORDING_NEEDED: importMoreErrors.
        issues.push(issue(
            "issuesTruncated",
            "More package errors were found.",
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
