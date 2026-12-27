#![cfg(unix)]

use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
    path::Path,
    process::Command,
};
use temp_dir::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_git-wire");

fn git(repo: &Path, args: &[&str]) {
    let result = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn upstream() -> TempDir {
    let repo = TempDir::new().unwrap();
    git(repo.path(), &["init", "-b", "main"]);
    git(repo.path(), &["config", "user.name", "Test"]);
    git(
        repo.path(),
        &["config", "user.email", "test@example.invalid"],
    );
    fs::create_dir_all(repo.path().join("src/real")).unwrap();
    fs::write(repo.path().join("src/real/file"), "upstream\n").unwrap();
    fs::write(repo.path().join("src/real/skip.test.rs"), "skip\n").unwrap();
    symlink("real/file", repo.path().join("src/link")).unwrap();
    symlink("real", repo.path().join("src/linked")).unwrap();
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-m", "fixture"]);
    repo
}

fn config(root: &Path, repo: &Path, src: &str, method: &str, exclude: &[&str]) {
    fs::write(
        root.join(".gitwire_local"),
        json!([{
            "url":repo, "rev":"main", "src":src, "dst":"nested/vendor",
            "mtd":method, "exclude":exclude
        }])
        .to_string(),
    )
    .unwrap();
}

fn cli(root: &Path, args: &[&str], code: i32) -> Value {
    let output = Command::new(BIN)
        .current_dir(root)
        .args(args)
        .args(["--local", "--format", "json"])
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(code),
        "args={args:?}\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn exclude_links_round_trip_with_every_retrieval_method() {
    let repo = upstream();
    for method in ["shallow", "shallow_no_sparse", "partial"] {
        for exclusions in [vec![], vec!["**/*.test.rs"]] {
            let root = TempDir::new().unwrap();
            config(root.path(), repo.path(), "src", method, &exclusions);
            let preview = cli(root.path(), &["sync", "--dry-run"], 0);
            let actions = preview["previews"][0]["actions"].as_array().unwrap();
            assert!(actions
                .iter()
                .any(|a| a["path"].as_str().unwrap().ends_with("/linked/file")));
            assert!(!root.path().join("nested").exists());
            cli(root.path(), &["sync"], 0);
            for file in ["link", "linked/file", "real/file"] {
                let dest = root.path().join("nested/vendor").join(file);
                assert!(!fs::symlink_metadata(&dest)
                    .unwrap()
                    .file_type()
                    .is_symlink());
                assert_eq!(fs::read_to_string(dest).unwrap(), "upstream\n");
            }
            assert_eq!(
                root.path()
                    .join("nested/vendor/linked/skip.test.rs")
                    .exists(),
                exclusions.is_empty()
            );
            cli(root.path(), &["check"], 0);
            assert_eq!(
                cli(root.path(), &["check", "--diff"], 0)["previews"][0]["diff"],
                ""
            );
            fs::write(
                root.path().join("nested/vendor/linked/file"),
                "local change\n",
            )
            .unwrap();
            let diff = cli(root.path(), &["check", "--diff"], 1);
            let diff = diff["previews"][0]["diff"].as_str().unwrap();
            assert!(diff.contains("-local change") && diff.contains("+upstream"));
        }
    }
}

#[test]
fn exclude_root_links_copy_contents_and_reject_directory_destinations() {
    let repo = upstream();
    for source in ["src/link", "src/linked"] {
        let root = TempDir::new().unwrap();
        config(
            root.path(),
            repo.path(),
            source,
            "shallow_no_sparse",
            &["**/*.test.rs"],
        );
        cli(root.path(), &["sync", "--dry-run"], 0);
        cli(root.path(), &["sync"], 0);
        let dest = root.path().join("nested/vendor");
        assert!(!fs::symlink_metadata(&dest)
            .unwrap()
            .file_type()
            .is_symlink());
        cli(root.path(), &["check"], 0);
        assert_eq!(
            cli(root.path(), &["check", "--diff"], 0)["previews"][0]["diff"],
            ""
        );
    }
    let root = TempDir::new().unwrap();
    config(
        root.path(),
        repo.path(),
        "src/link",
        "shallow_no_sparse",
        &["**/*.test.rs"],
    );
    fs::create_dir_all(root.path().join("nested/vendor")).unwrap();
    fs::write(root.path().join("nested/vendor/local"), "keep").unwrap();
    cli(root.path(), &["sync", "--dry-run"], 2);
    cli(root.path(), &["sync"], 2);
    assert_eq!(
        fs::read_to_string(root.path().join("nested/vendor/local")).unwrap(),
        "keep"
    );
}

#[test]
fn exclude_check_uses_content_equality_and_renders_diff_only_once() {
    let repo = upstream();
    let root = TempDir::new().unwrap();
    config(
        root.path(),
        repo.path(),
        "src/real/file",
        "shallow_no_sparse",
        &["*.test.rs"],
    );
    cli(root.path(), &["sync"], 0);
    let dest = root.path().join("nested/vendor");
    fs::set_permissions(&dest, fs::Permissions::from_mode(0o755)).unwrap();
    cli(root.path(), &["check"], 0);
    assert_eq!(
        cli(root.path(), &["check", "--diff"], 0)["previews"][0]["diff"],
        ""
    );
    fs::write(&dest, "local\n").unwrap();
    for (args, expected_count) in [(vec!["check"], 0), (vec!["check", "--diff"], 1)] {
        let trace = root.path().join("git-trace.log");
        fs::write(&trace, "").unwrap();
        let output = Command::new(BIN)
            .current_dir(root.path())
            .args(&args)
            .args(["--local", "--format", "json"])
            .env("GIT_TRACE", &trace)
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(1),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert_eq!(
            fs::read_to_string(&trace)
                .unwrap()
                .matches("built-in: git diff --no-index")
                .count(),
            expected_count
        );
        if expected_count == 1 {
            let output: Value = serde_json::from_slice(&output.stdout).unwrap();
            let diff = output["previews"][0]["diff"].as_str().unwrap();
            assert!(diff.contains("-local") && diff.contains("+upstream"));
            assert!(!diff.contains("old mode") && !diff.contains("new mode"));
        }
    }
}

#[test]
fn exclude_check_reports_broken_destination_links_as_differences() {
    let repo = upstream();
    for source in ["src/real/file", "src/real"] {
        let root = TempDir::new().unwrap();
        config(
            root.path(),
            repo.path(),
            source,
            "shallow_no_sparse",
            &["*.test.rs"],
        );
        fs::create_dir_all(root.path().join("nested")).unwrap();
        let destination = if source.ends_with("/file") {
            root.path().join("nested/vendor")
        } else {
            fs::create_dir(root.path().join("nested/vendor")).unwrap();
            root.path().join("nested/vendor/file")
        };
        symlink("missing-target", &destination).unwrap();
        cli(root.path(), &["check"], 1);
        let result = cli(root.path(), &["check", "--diff"], 1);
        assert!(result["previews"][0]["diff"]
            .as_str()
            .unwrap()
            .contains("missing-target"));
        assert_eq!(
            fs::read_link(&destination).unwrap(),
            Path::new("missing-target")
        );
        cli(root.path(), &["sync"], 0);
        cli(root.path(), &["check", "--diff"], 0);
    }
}
