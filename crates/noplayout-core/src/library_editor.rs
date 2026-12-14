//! Additive E2 portable-folder adapter. Reuses the ordinary folder import validation.
use super::*;
use crate::designed::api::PortableFile;

impl Library {
    /// Portable entries never name host paths. Materialize only into a private engine-owned
    /// stage, then use import_folder so schema/path/reference/publication rules stay unified.
    pub fn import_portable_files(&self, files: Vec<PortableFile>) -> Result<PackageVersion> {
        ensure!(
            !files.is_empty() && files.len() <= MAX_FILES,
            "invalid entry count"
        );
        let stage = self.stage()?;
        let mut budget = Budget::default();
        let mut names = std::collections::BTreeSet::new();
        for file in files {
            budget.entry()?;
            ensure!(!file.path.split('/').any(|p| p == "."), "path alias");
            let path = safe_relative(&file.path)?;
            budget.path(&file.path)?;
            ensure!(
                names.insert(file.path.to_lowercase()),
                "duplicate package path"
            );
            let bytes = decode(&file.bytes_base64)?;
            budget.bytes(bytes.len() as u64)?;
            let target = stage.0.join(path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut output = fs::File::create_new(target)?;
            output.write_all(&bytes)?;
        }
        self.import_folder(&stage.0)
    }
}
/// Strict RFC 4648 standard alphabet, padding and canonical unused bits. Bound the decoded
/// length before allocation; this decoder accepts no whitespace or URL-safe aliases.
fn decode(input: &str) -> Result<Vec<u8>> {
    ensure!(input.len().is_multiple_of(4), "invalid base64 length");
    let padding = input.bytes().rev().take_while(|b| *b == b'=').count();
    ensure!(padding <= 2, "invalid base64 padding");
    let len = input.len() / 4 * 3 - padding;
    ensure!(len as u64 <= MAX_FILE_BYTES, "file exceeds size limit");
    let mut output = Vec::with_capacity(len);
    for (index, chunk) in input.as_bytes().as_chunks::<4>().0.iter().enumerate() {
        let mut word = 0u32;
        for (offset, b) in chunk.iter().enumerate() {
            let value = match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                b'=' if index == input.len() / 4 - 1 && offset >= 4 - padding => 0,
                _ => bail!("invalid base64 alphabet"),
            };
            word = (word << 6) | u32::from(value);
        }
        if index == input.len() / 4 - 1 {
            ensure!(padding != 2 || word & 0xFFFF == 0, "noncanonical base64");
            ensure!(padding != 1 || word & 0xFF == 0, "noncanonical base64");
        }
        for shift in [16, 8, 0] {
            if output.len() < len {
                output.push((word >> shift) as u8);
            }
        }
    }
    Ok(output)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_copy_additions_cannot_overwrite_code_or_escape_staging() {
        let data = crate::editor::testing::temp_dir("editor-copy");
        let lib = Library::open(data.join("library")).unwrap();
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/basketball-ograf-package/bball-lower-third");
        let version = lib.import_folder(&fixture).unwrap();
        let files = lib.editor_inventory(&version.content_hash).unwrap();
        let main = version.manifest["main"].as_str().unwrap();
        for path in [main, "../escape", version.manifest_path.as_str()] {
            assert!(
                lib.editor_copy_with_files(
                    &version.content_hash,
                    version.manifest.clone(),
                    [(path.to_owned(), b"different".to_vec())].into()
                )
                .is_err()
            );
        }
        assert_eq!(lib.editor_inventory(&version.content_hash).unwrap(), files);
        assert_eq!(lib.graphics().unwrap()[0].versions.len(), 1);
        let _ = std::fs::remove_dir_all(data);
    }
    #[test]
    fn portable_base64_vectors_and_padding_fail_closed() {
        for (encoded, plain) in [
            ("", ""),
            ("Zg==", "f"),
            ("Zm8=", "fo"),
            ("Zm9v", "foo"),
            ("Zm9vYg==", "foob"),
        ] {
            assert_eq!(decode(encoded).unwrap(), plain.as_bytes());
        }
        for invalid in [
            "=", "====", "YQ=", "YR==", "Zm9=", "YQ==YQ==", "Y Q=", "____",
        ] {
            assert!(decode(invalid).is_err(), "{invalid}");
        }
    }
}
