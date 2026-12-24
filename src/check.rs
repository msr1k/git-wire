use std::path::Path;
use std::sync::Arc;

use cause::Cause;
use cause::cause;
use folder_compare::FolderCompare;
use temp_dir::TempDir;

use crate::common;
use crate::common::Target;
use crate::common::Parsed;
use crate::common::ErrorType;
use crate::common::ErrorType::*;
use crate::common::sequence::Operation;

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
        let identical = compare_with_temp(
            prefix,
            parsed,
            rootdir,
            tempdir.path(),
        )?;
        if self.diff {
            let mut report = common::preview::Preview::new(parsed);
            report.diff = Some(if identical { String::new() } else {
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


pub fn check(target: Target, mode: common::sequence::Mode, diff: bool, reports: common::preview::Reports) -> Result<bool, Cause<ErrorType>> {
    common::output::text(format_args!("git-wire check started\n"));
    let operation = Arc::new(CheckOperation { diff, reports });
    let result = common::sequence::sequence(
        target,
        operation,
        mode,
    )?;
    Ok(result)
}

fn compare_with_temp(prefix: &str, parsed: &Parsed, root: &str, temp: &Path) -> Result<bool, Cause<ErrorType>> {
    common::output::text(format_args!("  - {prefix}compare `src` and `dst`"));

    let temp_root = temp;
    let temp = common::join_repo_relative(temp, parsed.src.as_str());
    let root = common::join_repo_relative(Path::new(root), parsed.dst.as_str());

    if !parsed.exclude.is_empty() {
        let exclusions = common::exclude::Exclusions::new(&parsed.exclude)?;
        if !temp.is_dir() && exclusions.matches(Path::new(temp.file_name().unwrap())) {
            return Ok(true);
        }
        if !temp.exists() || (temp.is_dir() && !root.is_dir()) { return Ok(false); }
        let diff = common::preview::unified_diff_excluding(&temp, &root, &parsed.exclude)?;
        if !diff.is_empty() {
            common::output::text(format_args!("    {prefix}! included paths differ"));
        }
        return Ok(diff.is_empty());
    }

    use colored::*;

    if temp.is_file() {
        if !root.is_file() {
            common::output::text(format_args!("    {prefix}! destination {:?} is not a file", root));
            return Ok(false);
        }
        let source = std::fs::read(&temp)
            .map_err(|e| cause!(CheckFileReadError).src(e))?;
        let destination = std::fs::read(&root)
            .map_err(|e| cause!(CheckFileReadError).src(e))?;
        let identical = source == destination;
        if !identical {
            common::output::text(format_args!("    {prefix}! file {:?} is not identical to original", root));
        }
        return Ok(identical);
    }

    if !temp.is_dir() {
        common::output::text(format_args!("{}", format!("    {prefix}! source path {:?} is not a directory", temp).red()));
        return Ok(false);
    }
    if !root.is_dir() {
        common::output::text(format_args!("{}", format!("    {prefix}! destination path {:?} is not a directory", root).red()));
        return Ok(false);
    }

    let fc1 = FolderCompare::new(&temp, &root, &vec![])
        .or_else(|e| Err(cause!(CheckDifferenceExecutionError(e))))?;
    let fc2 = FolderCompare::new(&root, &temp, &vec![])
        .or_else(|e| Err(cause!(CheckDifferenceExecutionError(e))))?;

    let mut result = true;

    if fc1.new_files.len() > 0 {
        let temp_root = temp_root.to_str()
            .ok_or_else(|| cause!(CheckDifferenceStringReplaceError))?;
        for file in fc1.new_files {
            let file = file.to_str()
                .ok_or_else(|| cause!(CheckDifferenceStringReplaceError))?;
            let file = file.replace(temp_root, "");
            common::output::text(format_args!("{}", format!("    {prefix}! file {:?} does not exist", file).red()));
        }
        result = false;
    }
    if fc2.new_files.len() > 0 {
        for file in fc2.new_files {
            common::output::text(format_args!("{}", format!("    {prefix}! file {:?} does not exist on original", file).red()));
        }
        result = false;
    }
    if fc2.changed_files.len() > 0 {
        for file in fc2.changed_files {
            common::output::text(format_args!("{}", format!("    {prefix}! file {:?} is not identical to original", file).red()));
        }
        result = false;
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
