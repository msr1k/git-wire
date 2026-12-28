use std::process::Command;
use std::borrow::Cow;
use std::path::Path;

use cause::Cause;
use cause::cause;
use temp_dir::TempDir;


use super::ErrorType;
use super::ErrorType::*;
use super::Parsed;
use super::Method;

pub fn fetch_target_to_tempdir(prefix: &str, parsed: &Parsed)
    -> Result<TempDir, Cause<ErrorType>>
{
    let tempdir = TempDir::with_prefix(prefix)
        .or_else(|e| Err(cause!(TempDirCreationError).src(e)))?;

    git_clone(prefix, tempdir.path(), parsed)?;

    let method = match parsed.mtd.as_ref() {
        Some(Method::Partial) => git_checkout_partial,
        Some(Method::ShallowNoSparse) => git_checkout_shallow_no_sparse,
        Some(Method::Shallow) => git_checkout_shallow_with_sparse,
        None => git_checkout_shallow_with_sparse,
    };

    method(prefix, tempdir.path(), parsed)?;

    Ok(tempdir)
}

fn git_clone(prefix: &str, path: &Path, parsed: &Parsed) -> Result<(), Cause<ErrorType>> {
    super::output::text(format_args!("  - {prefix}clone --no-checkout: {}", parsed.url));

    let out = Command::new("git")
        .args([
            "-C",
            path.to_str().unwrap(),
            "clone",
            "--depth", "1",
            "--filter=blob:none",
            "--no-checkout",
            parsed.url.as_ref(),
            "./"
        ])
        .output()
        .or_else(|e| Err(cause!(GitCloneCommandError).src(e)))?;

    if out.status.success() {
        Ok(())
    } else {
        let error = String::from_utf8(out.stderr)
            .unwrap_or("Could not get even a error output of git clone command".into());
        Err(cause!(GitCloneCommandExitStatusError, error))
    }
}

fn git_checkout_partial(prefix: &str, path: &Path, parsed: &Parsed) -> Result<(), Cause<ErrorType>> {
    let rev = identify_commit_hash(path, parsed)?;
    let rev = if let Some(r) = rev {
        super::output::text(format_args!("  - {prefix}checkout partial: {} ({})", r, parsed.rev));
        r
    } else {
        super::output::text(format_args!("  - {prefix}checkout partial: {}", parsed.rev));
        parsed.rev.to_owned()
    };

    let out = Command::new("git")
        .args([
            "-C",
            path.to_str().unwrap(),
            "checkout",
            rev.as_ref(),
            "--",
            parsed.src.as_ref(),
        ])
        .output()
        .or_else(|e| Err(cause!(GitCheckoutCommandError).src(e)))?;

    if out.status.success() {
        Ok(())
    } else {
        let error = String::from_utf8(out.stderr)
            .unwrap_or("Could not get even a error output of git checkout command".into());
        Err(cause!(GitCheckoutCommandExitStatusError, error))
    }
}

fn git_checkout_shallow_no_sparse(prefix: &str, path:&Path, parsed: &Parsed) -> Result<(), Cause<ErrorType>> {
    git_checkout_shallow_core(prefix, path, parsed, false)
}

fn git_checkout_shallow_with_sparse(prefix: &str, path: &Path, parsed: &Parsed) -> Result<(), Cause<ErrorType>> {
    git_checkout_shallow_core(prefix, path, parsed, true)
}

fn git_checkout_shallow_core(prefix: &str, path: &Path, parsed: &Parsed, use_sparse: bool) -> Result<(), Cause<ErrorType>> {
    let rev = identify_commit_hash(path, parsed)?;
    let no_sparse = if use_sparse { "" } else { " (no sparse)" };
    let rev = if let Some(r) = rev {
        super::output::text(format_args!("  - {prefix}checkout shallow{}: {} ({})", no_sparse, r, parsed.rev));
        r
    } else {
        super::output::text(format_args!("  - {prefix}checkout shallow{}: {}", no_sparse, parsed.rev));
        parsed.rev.to_owned()
    };

    if use_sparse {

        // Make a kind of absolute path from repository root for sparse checkout.
        let sparse_path: Cow<'_, str> = if parsed.src.starts_with("/") {
            parsed.src.as_str().into()
        } else {
            format!("/{}", &parsed.src).into()
        };

        let out = Command::new("git")
            .args([
                "-C",
                path.to_str().unwrap(),
                "sparse-checkout",
                "set",
                "--no-cone",
                &sparse_path,
            ])
            .output();

        if out.is_err() || !out.unwrap().status.success() {
            // sparse-checkout command is optional, even if it failed,
            // subsequent sequence will be performed without any problem.
            super::output::text(format_args!("    - {prefix}Could not activate sparse-checkout feature."));
            super::output::text(format_args!("    - {prefix}Your git client might not support this feature."));
        }
    }

    let out = Command::new("git")
        .args([
            "-C",
            path.to_str().unwrap(),
            "fetch",
            "--depth",
            "1",
            "origin",
            rev.as_ref(),
        ])
        .output()
        .or_else(|e| Err(cause!(GitFetchCommandError).src(e)))?;

    if !out.status.success() {
        let error = String::from_utf8(out.stderr)
            .unwrap_or("Could not get even a error output of git checkout command".into());
        return Err(cause!(GitFetchCommandExitStatusError, error));
    }

    let out = Command::new("git")
        .args([
            "-C",
            path.to_str().unwrap(),
            "checkout",
            "FETCH_HEAD",
        ])
        .output()
        .or_else(|e| Err(cause!(GitCheckoutCommandError).src(e)))?;

    if out.status.success() {
        Ok(())
    } else {
        let error = String::from_utf8(out.stderr)
            .unwrap_or("Could not get even a error output of git checkout command".into());
        Err(cause!(GitCheckoutCommandExitStatusError, error))
    }

}

fn identify_commit_hash(path: &Path, parsed: &Parsed) -> Result<Option<String>, Cause<ErrorType>> {
    let out = Command::new("git")
        .args([
            "-C",
            path.to_str().unwrap(),
            "ls-remote",
            "--heads",
            "--tags",
            parsed.url.as_ref()
        ])
        .output()
        .or_else(|e| Err(cause!(GitLsRemoteCommandError).src(e)))?;

    if !out.status.success() {
        let error = String::from_utf8(out.stderr)
            .unwrap_or("Could not get even a error output of git checkout command".into());
        return Err(cause!(GitLsRemoteCommandExitStatusError).msg(error));
    }

    let stdout = String::from_utf8(out.stdout)
        .or_else(|e| Err(cause!(GitLsRemoteCommandStdoutDecodeError).src(e)))?;
    Ok(remote_ref_hash(&stdout, &parsed.rev).map(str::to_owned))
}

// Checkout and pinning must agree. For an annotated tag, prefer the
// peeled ref so both operations use the commit ID.
pub(crate) fn remote_ref_hash<'a>(refs: &'a str, rev: &str) -> Option<&'a str> {
    let lookup = |wanted: &str| {
        refs.lines()
            .filter_map(|line| line.split_once('\t'))
            .find_map(|(hash, name)| (name == wanted).then_some(hash))
    };
    let tag_hash = |tag: &str| lookup(&format!("{tag}^{{}}")).or_else(|| lookup(tag));

    if rev.starts_with("refs/heads/") {
        return lookup(rev);
    }
    if rev.starts_with("refs/tags/") {
        return tag_hash(rev);
    }
    lookup(&format!("refs/heads/{rev}")).or_else(|| tag_hash(&format!("refs/tags/{rev}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs;

    #[test]
    fn qualified_refs_disambiguate_branches_and_annotated_tags() {
        let refs = "object\trefs/tags/v1\ncommit\trefs/tags/v1^{}\nbranch\trefs/heads/v1\n";
        assert_eq!(remote_ref_hash(refs, "v1"), Some("branch"));
        assert_eq!(remote_ref_hash(refs, "refs/heads/v1"), Some("branch"));
        assert_eq!(remote_ref_hash(refs, "refs/tags/v1"), Some("commit"));
        assert_eq!(remote_ref_hash(refs, "refs/tags/v"), None);
    }

    fn run_git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .expect("failed to execute git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn fetch_does_not_change_cwd_on_error() {
        let before = env::current_dir().unwrap();
        let parsed = Parsed {
            name: None,
            dsc: None,
            url: "file:///nonexistent/repo.git".to_string(),
            rev: "main".to_string(),
            src: "src".to_string(),
            dst: "dst".to_string(),
            mtd: None,
            track: None,
            exclude: Vec::new(),
        };

        let result = fetch_target_to_tempdir("test-cwd-err-", &parsed);
        let after = env::current_dir().unwrap();

        assert!(result.is_err());
        assert_eq!(before, after);
    }

    #[test]
    fn fetch_does_not_change_cwd_on_success() {
        let before = env::current_dir().unwrap();

        // Set up a temporary local git repository compatible with shallow/filtered clone.
        let origin = TempDir::with_prefix("git-wire-origin-").unwrap();
        let origin_path = origin.path();
        run_git(origin_path, &["init", "-b", "main"]);
        run_git(origin_path, &["config", "user.name", "test"]);
        run_git(origin_path, &["config", "user.email", "test@example.com"]);
        run_git(origin_path, &["config", "uploadpack.allowfilter", "true"]);
        run_git(origin_path, &["config", "uploadpack.allowanysha1inwant", "true"]);

        let src_dir = origin_path.join("src");
        fs::create_dir_all(&src_dir).unwrap();
        fs::write(src_dir.join("hello.txt"), "hello git-wire").unwrap();

        run_git(origin_path, &["add", "."]);
        run_git(origin_path, &["commit", "-m", "initial"]);

        let url = format!("file://{}", origin_path.to_str().unwrap());
        let parsed = Parsed {
            name: None,
            dsc: None,
            url,
            rev: "main".to_string(),
            src: "src".to_string(),
            dst: "dst".to_string(),
            mtd: Some(Method::Shallow),
            track: None,
            exclude: Vec::new(),
        };

        let result = fetch_target_to_tempdir("test-cwd-ok-", &parsed);
        let after = env::current_dir().unwrap();

        assert_eq!(before, after);
        let tempdir = result.expect("fetch from local temp repo should succeed");
        let content = fs::read_to_string(tempdir.path().join("src/hello.txt")).unwrap();
        assert_eq!(content, "hello git-wire");
    }
}
