use std::path::Path;

use cause::{cause, Cause};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

use super::{
    preview::{self, Action},
    ErrorType,
};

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

    pub fn matches(&self, relative: &Path) -> bool {
        relative
            .ancestors()
            .filter(|p| !p.as_os_str().is_empty())
            .any(|p| self.0.is_match(p))
    }

    /// Plan first so a protected descendant prevents a conflicting replacement
    /// before any destination changes are made.
    pub fn sync_plan(
        &self,
        source: &Path,
        destination: &Path,
    ) -> Result<Vec<Action>, Cause<ErrorType>> {
        let mut actions = Vec::new();
        let relative = if source.is_dir() {
            Path::new("")
        } else {
            Path::new(source.file_name().unwrap())
        };
        self.merge(source, destination, relative, true, &mut actions)?;
        Ok(actions)
    }

    fn remove(
        &self,
        path: &Path,
        relative: &Path,
        actions: &mut Vec<Action>,
    ) -> Result<bool, Cause<ErrorType>> {
        if self.matches(relative) {
            return Ok(false);
        }
        let Some(meta) = preview::metadata(path)? else {
            return Ok(true);
        };
        let mut removable = true;
        if meta.is_dir() {
            for child in preview::children(path)? {
                removable &=
                    self.remove(&child, &relative.join(child.file_name().unwrap()), actions)?;
            }
        }
        if removable {
            actions.push(Action {
                action: "remove",
                path: path.into(),
            });
        }
        Ok(removable)
    }

    fn merge(
        &self,
        source: &Path,
        destination: &Path,
        relative: &Path,
        inspect_destination: bool,
        actions: &mut Vec<Action>,
    ) -> Result<(), Cause<ErrorType>> {
        if self.matches(relative) {
            return Ok(());
        }
        let src = preview::metadata(source)?.ok_or_else(|| {
            cause!(ErrorType::MoveFromTempToDestError)
                .msg(format!("Missing source: {}", source.display()))
        })?;
        let dst = if inspect_destination {
            preview::metadata(destination)?
        } else {
            None
        };
        if src.is_dir() {
            if let Some(meta) = &dst {
                if !meta.is_dir() {
                    self.remove(destination, relative, actions)?;
                }
            }
            if !dst.as_ref().is_some_and(|m| m.is_dir()) {
                actions.push(Action {
                    action: "create_directory",
                    path: destination.into(),
                });
            } else {
                for child in preview::children(destination)? {
                    let name = child.file_name().unwrap();
                    if preview::metadata(&source.join(name))?.is_none() {
                        self.remove(&child, &relative.join(name), actions)?;
                    }
                }
            }
            for child in preview::children(source)? {
                let name = child.file_name().unwrap();
                self.merge(
                    &child,
                    &destination.join(name),
                    &relative.join(name),
                    dst.as_ref().is_some_and(|m| m.is_dir()),
                    actions,
                )?;
            }
        } else {
            if dst.is_some() && !self.remove(destination, relative, actions)? {
                return Err(cause!(ErrorType::MoveFromTempToDestError).msg(format!(
                    "Cannot replace directory containing excluded paths: {}",
                    destination.display()
                )));
            }
            actions.push(Action {
                action: "create_file",
                path: destination.into(),
            });
        }
        Ok(())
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
