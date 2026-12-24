use std::path::Path;
use std::sync::Arc;

use cause::Cause;
use temp_dir::TempDir;

use crate::common;
use crate::common::sequence::Operation;
use crate::common::ErrorType;
use crate::common::Parsed;
use crate::common::Target;

struct CheckOperation {
    diff: bool,
    reports: common::preview::Reports,
}

impl Operation for CheckOperation {
    fn kind(&self) -> &'static str {
        "check"
    }

    fn operate(
        &self,
        prefix: &str,
        parsed: &Parsed,
        rootdir: &String,
        tempdir: &TempDir,
    ) -> Result<bool, Cause<ErrorType>> {
        let identical = compare_with_temp(prefix, parsed, rootdir, tempdir.path())?;
        if self.diff {
            let mut report = common::preview::Preview::new(parsed);
            report.diff = Some(if identical {
                String::new()
            } else {
                common::preview::unified_diff_excluding(
                    &common::join_repo_relative(tempdir.path(), &parsed.src),
                    &common::join_repo_relative(Path::new(rootdir), &parsed.dst),
                    &parsed.exclude,
                )?
            });
            self.reports.lock().unwrap().push(report);
        }
        Ok(identical)
    }
}

pub fn check(
    target: Target,
    mode: common::sequence::Mode,
    diff: bool,
    reports: common::preview::Reports,
) -> Result<bool, Cause<ErrorType>> {
    common::output::text(format_args!("git-wire check started\n"));
    let operation = Arc::new(CheckOperation { diff, reports });
    let result = common::sequence::sequence(target, operation, mode)?;
    Ok(result)
}

fn compare_with_temp(
    prefix: &str,
    parsed: &Parsed,
    root: &str,
    temp: &Path,
) -> Result<bool, Cause<ErrorType>> {
    common::output::text(format_args!("  - {prefix}compare `src` and `dst`"));

    let temp = common::join_repo_relative(temp, parsed.src.as_str());
    let root = common::join_repo_relative(Path::new(root), parsed.dst.as_str());

    let exclusions = common::exclude::Exclusions::new(&parsed.exclude)?;
    if !temp.is_dir() && exclusions.matches(Path::new(temp.file_name().unwrap())) {
        return Ok(true);
    }

    use colored::*;

    if temp.is_file() {
        if !root.is_file() {
            common::output::text(format_args!(
                "    {prefix}! destination {:?} is not a file",
                root
            ));
            return Ok(false);
        }
        let identical = common::tree::Tree::same_file_contents(&temp, &root)?;
        if !identical {
            common::output::text(format_args!(
                "    {prefix}! file {:?} is not identical to original",
                root
            ));
        }
        return Ok(identical);
    }

    if !temp.is_dir() {
        common::output::text(format_args!(
            "{}",
            format!("    {prefix}! source path {:?} is not a directory", temp).red()
        ));
        return Ok(false);
    }
    if !root.is_dir() {
        common::output::text(format_args!(
            "{}",
            format!(
                "    {prefix}! destination path {:?} is not a directory",
                root
            )
            .red()
        ));
        return Ok(false);
    }

    let source = common::tree::Tree::read(&temp, Path::new(""), &exclusions)?.unwrap();
    let destination = common::tree::Tree::read(&root, Path::new(""), &exclusions)?.unwrap();
    let source_files = source.files();
    let destination_files = destination.files();
    let mut result = true;
    for (relative, file) in &source_files {
        if let Some(other) = destination_files.get(relative) {
            if !common::tree::Tree::same_file_contents(file, other)? {
                common::output::text(format_args!(
                    "    {prefix}! file {:?} is not identical to original",
                    other
                ));
                result = false;
            }
        } else {
            common::output::text(format_args!(
                "    {prefix}! file {:?} does not exist",
                relative
            ));
            result = false;
        }
    }
    for (relative, file) in &destination_files {
        if !source_files.contains_key(relative) {
            common::output::text(format_args!(
                "    {prefix}! file {:?} does not exist on original",
                file
            ));
            result = false;
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn compare_with_temp_treats_leading_slash_as_repo_relative() {
        let temp = TempDir::with_prefix("git-wire-check-temp-").unwrap();
        let root = TempDir::with_prefix("git-wire-check-root-").unwrap();

        let src_dir = temp.path().join("src");
        let dst_dir = root.path().join("dst");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();
        fs::write(src_dir.join("hello.txt"), "hello").unwrap();
        fs::write(dst_dir.join("hello.txt"), "hello").unwrap();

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
        let identical = compare_with_temp("", &parsed, root_str, temp.path()).unwrap();
        assert!(identical);
    }
}

#[cfg(all(test, unix))]
mod exclude_regressions {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn exclude_check_ignores_executable_mode_like_unfiltered_check() {
        let source = TempDir::new().unwrap();
        let root = TempDir::new().unwrap();
        fs::write(source.path().join("file"), "same contents").unwrap();
        fs::write(root.path().join("vendor"), "same contents").unwrap();
        fs::set_permissions(
            source.path().join("file"),
            fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        fs::set_permissions(
            root.path().join("vendor"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        for patterns in [vec![], vec!["*.test.rs"]] {
            let parsed: Parsed = serde_json::from_value(serde_json::json!({
                "url":"unused", "rev":"main", "src":"file", "dst":"vendor", "exclude":patterns
            }))
            .unwrap();
            assert!(
                compare_with_temp("", &parsed, root.path().to_str().unwrap(), source.path())
                    .unwrap(),
                "identical contents reported as different for exclude={patterns:?}"
            );
        }
    }
}
