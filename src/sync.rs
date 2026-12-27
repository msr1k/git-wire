use std::path::{Path, PathBuf};

mod plan;
use std::sync::Arc;

use crate::common;
use cause::cause;
use cause::Cause;
use temp_dir::TempDir;

use crate::common::sequence::Operation;
use crate::common::ErrorType;
use crate::common::ErrorType::*;
use crate::common::Parsed;
use crate::common::Target;

struct SyncOperation {
    dry_run: bool,
    reports: common::preview::Reports,
}

impl Operation for SyncOperation {
    fn kind(&self) -> &'static str {
        if self.dry_run {
            "sync dry-run"
        } else {
            "sync"
        }
    }

    fn validate_targets(&self, targets: &[Parsed]) -> Result<(), Cause<ErrorType>> {
        if self.dry_run {
            let mut destinations = std::collections::BTreeSet::new();
            for target in targets {
                let path = common::join_repo_relative(Path::new(""), &target.dst);
                if !destinations.insert(path.clone()) {
                    return Err(
                        cause!(PreviewError).msg(format!("Duplicate destination: {:?}", path))
                    );
                }
            }
            for path in &destinations {
                for ancestor in path.ancestors().skip(1) {
                    if destinations.contains(ancestor) {
                        return Err(cause!(PreviewError).msg(format!(
                            "Overlapping destinations: {:?} and {:?}",
                            ancestor, path
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    fn operate(
        &self,
        prefix: &str,
        parsed: &Parsed,
        rootdir: &String,
        tempdir: &TempDir,
    ) -> Result<bool, Cause<ErrorType>> {
        if self.dry_run {
            let actions = preview_sync(parsed, rootdir, tempdir.path())?;
            let mut report = common::preview::Preview::new(parsed);
            report.actions = Some(actions);
            self.reports.lock().unwrap().push(report);
            return Ok(true);
        }
        move_from_temp(prefix, parsed, rootdir, tempdir.path()).map(|_| true)
    }
}

pub fn sync(
    target: Target,
    mode: common::sequence::Mode,
    dry_run: bool,
    reports: common::preview::Reports,
) -> Result<bool, Cause<ErrorType>> {
    common::output::text(format_args!(
        "git-wire sync{} started\n",
        if dry_run { " dry-run" } else { "" }
    ));
    let operation = Arc::new(SyncOperation { dry_run, reports });
    common::sequence::sequence(target, operation, mode)?;
    Ok(true)
}

fn move_from_temp(
    prefix: &str,
    parsed: &Parsed,
    root: &str,
    temp: &Path,
) -> Result<(), Cause<ErrorType>> {
    common::output::text(format_args!("  - {prefix}copy from `src` to `dst`"));

    let from = common::join_repo_relative(temp, parsed.src.as_str());
    let to = common::join_repo_relative(Path::new(root), parsed.dst.as_str());

    let exclusions = common::exclude::Exclusions::new(&parsed.exclude)?;
    plan::SyncPlan::build(&from, &to, &exclusions)?.execute()
}

fn preview_sync(
    parsed: &Parsed,
    root: &str,
    temp: &Path,
) -> Result<Vec<common::preview::Action>, Cause<ErrorType>> {
    let from = common::join_repo_relative(temp, &parsed.src);
    let to = common::join_repo_relative(Path::new(root), &parsed.dst);
    let exclusions = common::exclude::Exclusions::new(&parsed.exclude)?;
    Ok(plan::SyncPlan::build(&from, &to, &exclusions)?.preview())
}

fn missing_parent_directories(to: &Path) -> Result<Vec<PathBuf>, Cause<ErrorType>> {
    let mut missing = Vec::new();
    let mut parent = to.parent();
    while let Some(path) = parent {
        match std::fs::metadata(path) {
            Ok(meta) if meta.is_dir() => break,
            Ok(_) => {
                return Err(cause!(MoveFromTempToDestError)
                    .msg(format!("Parent is not a directory: {:?}", path)))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => missing.push(path.to_path_buf()),
            Err(e) => return Err(common::preview::io_error(e)),
        }
        parent = path.parent();
    }
    missing.reverse();
    Ok(missing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn move_from_temp_treats_leading_slash_as_repo_relative() {
        let temp = TempDir::with_prefix("git-wire-sync-temp-").unwrap();
        let root = TempDir::with_prefix("git-wire-sync-root-").unwrap();

        let src_dir = temp.path().join("src");
        fs::create_dir_all(&src_dir).unwrap();
        fs::write(src_dir.join("hello.txt"), "hello").unwrap();

        let parsed = Parsed {
            name: None,
            dsc: None,
            url: "https://example.com/repo".to_string(),
            rev: "main".to_string(),
            src: "/src".to_string(),
            dst: "/dst".to_string(),
            mtd: None,
            track: None,
            exclude: Vec::new(),
        };

        let root_str = root.path().to_str().unwrap();
        move_from_temp("", &parsed, root_str, temp.path()).unwrap();

        let copied = fs::read_to_string(root.path().join("dst/hello.txt")).unwrap();
        assert_eq!(copied, "hello");
    }
}

#[cfg(test)]
mod exclude_regressions {
    use super::*;
    use std::fs;

    fn entry(src: &str) -> Parsed {
        serde_json::from_value(serde_json::json!({
            "url": "unused", "rev": "main", "src": src, "dst": "vendor",
            "exclude": ["**/*.test.rs"]
        }))
        .unwrap()
    }

    #[test]
    fn exclude_single_file_keeps_destination_directory() {
        let source = TempDir::new().unwrap();
        let root = TempDir::new().unwrap();
        fs::write(source.path().join("file"), "upstream").unwrap();
        fs::create_dir(root.path().join("vendor")).unwrap();
        fs::write(root.path().join("vendor/local"), "keep").unwrap();
        let parsed = entry("file");
        let root_str = root.path().to_str().unwrap();
        assert!(
            preview_sync(&parsed, root_str, source.path()).is_err(),
            "dry-run accepted replacing a destination directory with a single file"
        );
        assert!(move_from_temp("", &parsed, root_str, source.path()).is_err());
        assert_eq!(
            fs::read_to_string(root.path().join("vendor/local")).unwrap(),
            "keep"
        );
    }

    #[cfg(unix)]
    #[test]
    fn exclude_source_file_link_copies_contents() {
        let source = TempDir::new().unwrap();
        let root = TempDir::new().unwrap();
        fs::write(source.path().join("real"), "upstream").unwrap();
        std::os::unix::fs::symlink("real", source.path().join("link")).unwrap();
        move_from_temp(
            "",
            &entry("link"),
            root.path().to_str().unwrap(),
            source.path(),
        )
        .unwrap();
        let output = root.path().join("vendor");
        assert!(
            !fs::symlink_metadata(&output)
                .unwrap()
                .file_type()
                .is_symlink(),
            "sync created a symlink instead of copying source contents"
        );
        assert_eq!(fs::read_to_string(output).unwrap(), "upstream");
    }

    #[cfg(unix)]
    #[test]
    fn exclude_source_directory_link_copies_filtered_contents() {
        let source = TempDir::new().unwrap();
        let root = TempDir::new().unwrap();
        fs::create_dir(source.path().join("real")).unwrap();
        fs::write(source.path().join("real/keep"), "upstream").unwrap();
        fs::write(source.path().join("real/skip.test.rs"), "excluded").unwrap();
        std::os::unix::fs::symlink("real", source.path().join("link")).unwrap();
        let parsed = entry("link");
        move_from_temp("", &parsed, root.path().to_str().unwrap(), source.path()).unwrap();
        let output = root.path().join("vendor");
        assert!(output.is_dir(), "sync produced a broken directory link");
        assert_eq!(fs::read_to_string(output.join("keep")).unwrap(), "upstream");
        assert!(!output.join("skip.test.rs").exists());
    }
}

#[cfg(all(test, unix))]
mod source_validation_tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn invalid_source_links_fail_before_any_destination_changes() {
        for (target, name) in [("missing", "broken"), (".", "cycle")] {
            let source = TempDir::new().unwrap();
            let root = TempDir::new().unwrap();
            fs::create_dir(source.path().join("src")).unwrap();
            fs::write(source.path().join("src/file"), "upstream").unwrap();
            symlink(target, source.path().join("src").join(name)).unwrap();
            fs::create_dir(root.path().join("vendor")).unwrap();
            fs::write(root.path().join("vendor/local"), "keep").unwrap();
            for exclude in [vec![], vec!["*.test.rs"]] {
                let parsed: Parsed = serde_json::from_value(serde_json::json!({
                    "url":"unused", "rev":"main", "src":"src", "dst":"vendor", "exclude":exclude
                }))
                .unwrap();
                let root_str = root.path().to_str().unwrap();
                assert!(preview_sync(&parsed, root_str, source.path()).is_err());
                assert!(move_from_temp("", &parsed, root_str, source.path()).is_err());
                assert_eq!(
                    fs::read_to_string(root.path().join("vendor/local")).unwrap(),
                    "keep"
                );
                assert!(!root.path().join("vendor/file").exists());
            }
        }
    }
}
