use std::path::Path;

use cause::{cause, Cause};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

use super::ErrorType;

pub struct Exclusions(GlobSet);

impl Exclusions {
    pub fn new(patterns: &[String]) -> Result<Self, Cause<ErrorType>> {
        let mut builder = GlobSetBuilder::new();
        for pattern in patterns {
            let glob = GlobBuilder::new(pattern)
                .literal_separator(true)
                .build()
                .map_err(|e| {
                    cause!(ErrorType::DotGitWireFileSoundnessError)
                        .msg(format!("Invalid exclude pattern {pattern:?}: {e}"))
                })?;
            builder.add(glob);
        }
        Ok(Self(builder.build().map_err(|e| {
            cause!(ErrorType::DotGitWireFileSoundnessError).src(e)
        })?))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn matches(&self, relative: &Path) -> bool {
        relative
            .ancestors()
            .filter(|p| !p.as_os_str().is_empty())
            .any(|p| self.0.is_match(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_paths_are_root_relative_and_matching_ancestors_exclude_descendants() {
        let exclusions = Exclusions::new(&[
            "**/*.test.rs".into(),
            "README.md".into(),
            "local".into(),
            "*.tmp".into(),
        ])
        .unwrap();
        for path in [
            "unit.test.rs",
            "nested/unit.test.rs",
            "README.md",
            "local/deep/file",
            ".hidden.tmp",
        ] {
            assert!(exclusions.matches(Path::new(path)), "{path}");
        }
        for path in [
            "nested/README.md",
            "nested/file.tmp",
            "nested/local/file",
            "readme.md",
            "",
        ] {
            assert!(!exclusions.matches(Path::new(path)), "{path}");
        }
    }
}
