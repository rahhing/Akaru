use crate::ModelSpec;

impl ModelSpec {
    pub fn has_pinned_files(&self) -> bool {
        let Some((owner, name)) = self.repository.split_once('/') else {
            return false;
        };

        matches!(owner, "hexgrad" | "Qwen")
            && safe_component(name)
            && hex(self.revision, 40)
            && !self.files.is_empty()
            && self.files.iter().all(|file| {
                file.path.split('/').all(safe_component) && file.bytes != 0 && hex(file.sha256, 64)
            })
    }
}

fn hex(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn safe_component(name: &str) -> bool {
    !matches!(name, "" | "." | ".." | ".verified")
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

#[cfg(test)]
mod tests {
    use crate::{ModelFile, catalog};

    #[test]
    fn catalog_downloads_are_pinned_to_official_owners() {
        for spec in catalog() {
            assert!(
                spec.files.is_empty() || spec.has_pinned_files(),
                "{}",
                spec.name
            );
        }
    }

    #[test]
    fn rejects_moving_revisions_untrusted_paths_and_incomplete_files() {
        let mut spec = catalog()[0];

        spec.files = &[ModelFile {
            path: "voices/test.bin",
            bytes: 1,
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        }];
        spec.revision = "0123456789abcdef0123456789abcdef01234567";

        assert!(spec.has_pinned_files());

        for revision in ["", "main", "0123456789abcdef0123456789abcdef0123456g"] {
            assert!(!crate::ModelSpec { revision, ..spec }.has_pinned_files());
        }
        for repository in ["other/model", "Qwen/../model", "hexgrad/"] {
            assert!(!crate::ModelSpec { repository, ..spec }.has_pinned_files());
        }

        spec.files = &[ModelFile {
            path: "test",
            bytes: 0,
            sha256: "",
        }];

        assert!(!spec.has_pinned_files());
    }
}
