const BIN: &str = env!("CARGO_BIN_EXE_git-wire");

fn run_git(dir: &std::path::Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("failed to execute git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn local_config(cwd: &std::path::Path, url: &std::path::Path, rev: &str) {
    let config = serde_json::json!([{
        "name":"sample", "dsc":"sample description", "url":url,
        "rev":rev, "src":"src", "dst":"vendor/src", "mtd":"shallow"
    }]);
    std::fs::write(
        cwd.join(".gitwire_local"),
        serde_json::to_vec_pretty(&config).unwrap(),
    )
    .unwrap();
}

#[test]
fn list_and_validate_read_local_config_and_list_json_contains_configured_fields() {
    let cwd = temp_dir::TempDir::new().unwrap();
    local_config(cwd.path(), std::path::Path::new("/example/repo"), "main");

    let valid = std::process::Command::new(BIN)
        .current_dir(cwd.path())
        .env("PATH", cwd.path())
        .args(["validate", "--local", "--format", "json"])
        .output()
        .unwrap();
    assert!(
        valid.status.success(),
        "{}",
        String::from_utf8_lossy(&valid.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&valid.stdout).unwrap()["status"],
        "valid"
    );

    let listed = std::process::Command::new(BIN)
        .current_dir(cwd.path())
        .args(["list", "--local", "--format", "json"])
        .output()
        .unwrap();
    assert!(
        listed.status.success(),
        "{}",
        String::from_utf8_lossy(&listed.stderr)
    );
    let entries: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    assert_eq!(entries.as_array().unwrap().len(), 1);
    assert_eq!(entries[0]["name"], "sample");
    assert_eq!(entries[0]["dsc"], "sample description");
    assert_eq!(entries[0]["rev"], "main");
    assert_eq!(entries[0]["src"], "src");
    assert_eq!(entries[0]["dst"], "vendor/src");
    assert_eq!(entries[0]["mtd"], "shallow");
}

#[test]
fn validate_rejects_duplicate_names_without_network_access() {
    let cwd = temp_dir::TempDir::new().unwrap();
    let entry = serde_json::json!({"name":"dup", "url":"https://invalid.example/repo", "rev":"main", "src":"src", "dst":"dst"});
    std::fs::write(
        cwd.path().join(".gitwire_local"),
        serde_json::to_vec(&vec![entry.clone(), entry]).unwrap(),
    )
    .unwrap();
    let output = std::process::Command::new(BIN)
        .current_dir(cwd.path())
        .env("PATH", cwd.path())
        .args(["validate", "--local", "--format", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()["status"],
        "error"
    );
}

#[test]
fn lock_pins_remote_ref_and_update_refreshes_tracked_hash() {
    let repo = upstream();
    let config_dir = temp_dir::TempDir::new().unwrap();
    local_config(config_dir.path(), repo.path(), "main");

    let lock = std::process::Command::new(BIN)
        .current_dir(config_dir.path())
        .args(["lock", "--local"])
        .output()
        .unwrap();
    assert!(
        lock.status.success(),
        "{}",
        String::from_utf8_lossy(&lock.stderr)
    );
    let pinned: serde_json::Value =
        serde_json::from_slice(&std::fs::read(config_dir.path().join(".gitwire_local")).unwrap())
            .unwrap();
    let first_hash = pinned[0]["rev"].as_str().unwrap().to_owned();
    assert_eq!(first_hash, run_git(repo.path(), &["rev-parse", "HEAD"]));
    assert_eq!(pinned[0]["track"], "main");

    std::fs::write(repo.path().join("src/file"), "second").unwrap();
    run_git(repo.path(), &["add", "."]);
    run_git(repo.path(), &["commit", "-m", "second"]);
    let destination = config_dir.path().join("vendor/src/file");
    std::fs::create_dir_all(config_dir.path().join("vendor")).unwrap();
    cli_json(config_dir.path(), &["sync", "--local"], 0);
    assert_eq!(std::fs::read_to_string(&destination).unwrap(), "first");
    let update = std::process::Command::new(BIN)
        .current_dir(config_dir.path())
        .args(["update", "--local"])
        .output()
        .unwrap();
    assert!(
        update.status.success(),
        "{}",
        String::from_utf8_lossy(&update.stderr)
    );
    let updated: serde_json::Value =
        serde_json::from_slice(&std::fs::read(config_dir.path().join(".gitwire_local")).unwrap())
            .unwrap();
    assert_eq!(
        updated[0]["rev"],
        run_git(repo.path(), &["rev-parse", "HEAD"])
    );
    assert_eq!(updated[0]["track"], "main");
    cli_json(config_dir.path(), &["sync", "--local"], 0);
    assert_eq!(std::fs::read_to_string(destination).unwrap(), "second");
}

fn upstream() -> temp_dir::TempDir {
    let repo = temp_dir::TempDir::new().unwrap();
    run_git(repo.path(), &["init", "-b", "main"]);
    run_git(repo.path(), &["config", "user.email", "test@example.com"]);
    run_git(repo.path(), &["config", "user.name", "Git Wire Test"]);
    std::fs::create_dir_all(repo.path().join("src")).unwrap();
    std::fs::write(repo.path().join("src/file"), "first").unwrap();
    run_git(repo.path(), &["add", "."]);
    run_git(repo.path(), &["commit", "-m", "first"]);
    repo
}

fn cli_json(dir: &std::path::Path, args: &[&str], code: i32) -> serde_json::Value {
    let output = std::process::Command::new(BIN)
        .current_dir(dir)
        .args(args)
        .args(["--format", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(code), "{args:?}: {output:?}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    if code == 2 {
        assert_eq!(value["status"], "error", "{args:?}: {value}");
        assert!(
            value["message"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty()),
            "{args:?}: {value}"
        );
    }
    value
}

#[test]
fn fetch_rejects_a_branch_suffix_without_writing_the_destination() {
    let repo = upstream();
    run_git(repo.path(), &["branch", "topic/release"]);
    let dir = temp_dir::TempDir::new().unwrap();
    local_config(dir.path(), repo.path(), "release");

    cli_json(dir.path(), &["sync", "--local"], 2);
    assert!(!dir.path().join("vendor").exists());
}

#[test]
fn fetch_matches_tag_names_literally() {
    let repo = upstream();
    run_git(repo.path(), &["tag", "-a", "v1.0(legacy", "-m", "release"]);
    let dir = temp_dir::TempDir::new().unwrap();
    local_config(dir.path(), repo.path(), "v1.0(legacy");

    cli_json(dir.path(), &["sync", "--local"], 0);
    assert_eq!(std::fs::read(dir.path().join("vendor/src/file")).unwrap(), b"first");
}

#[test]
fn fetch_prefers_the_same_named_branch_as_lock() {
    let repo = upstream();
    run_git(repo.path(), &["tag", "main"]);
    std::fs::write(repo.path().join("src/file"), "second").unwrap();
    run_git(repo.path(), &["commit", "-am", "advance the branch"]);
    let dir = temp_dir::TempDir::new().unwrap();
    local_config(dir.path(), repo.path(), "main");

    cli_json(dir.path(), &["sync", "--local"], 0);
    cli_json(dir.path(), &["lock", "--local"], 0);
    cli_json(dir.path(), &["check", "--local"], 0);
    assert_eq!(std::fs::read(dir.path().join("vendor/src/file")).unwrap(), b"second");
}

#[test]
fn annotated_tag_pins_its_commit_even_when_update_is_run_first() {
    let repo = upstream();
    run_git(repo.path(), &["tag", "-a", "v1", "-m", "release"]);
    run_git(
        repo.path(),
        &["commit", "--allow-empty", "-m", "advance main"],
    );
    assert_ne!(
        run_git(repo.path(), &["rev-parse", "HEAD"]),
        run_git(repo.path(), &["rev-parse", "v1^{commit}"])
    );
    let dir = temp_dir::TempDir::new().unwrap();
    local_config(dir.path(), repo.path(), "v1");
    cli_json(dir.path(), &["update", "--local"], 0);
    let list = cli_json(dir.path(), &["list", "--local"], 0);
    assert_eq!(
        list[0]["rev"],
        run_git(repo.path(), &["rev-parse", "v1^{commit}"])
    );
    assert_eq!(list[0]["track"], "v1");
}

#[test]
fn hash_only_config_is_unchanged_even_if_remote_is_unavailable() {
    let dir = temp_dir::TempDir::new().unwrap();
    local_config(dir.path(), &dir.path().join("absent"), &"a".repeat(40));
    let file = dir.path().join(".gitwire_local");
    let before = std::fs::read(&file).unwrap();
    for command in ["lock", "update"] {
        let result = cli_json(dir.path(), &[command, "--local"], 0);
        assert_eq!(result["status"], "updated");
        assert_eq!(result["changed"].as_u64(), Some(0));
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }
}

#[test]
fn unresolved_second_entry_preserves_entire_config() {
    let repo = upstream();
    let dir = temp_dir::TempDir::new().unwrap();
    let entries = ["main", "missing"].map(|rev| {
        serde_json::json!({
            "url":repo.path(), "rev":rev, "src":"src", "dst":"dst"
        })
    });
    let before = serde_json::to_vec(&entries).unwrap();
    let file = dir.path().join(".gitwire_local");
    std::fs::write(&file, &before).unwrap();
    for command in ["lock", "update"] {
        assert_eq!(
            cli_json(dir.path(), &[command, "--local"], 2)["status"],
            "error"
        );
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }
}

#[test]
fn parallel_check_reports_content_differences_and_runtime_errors() {
    let repo = upstream();
    let dir = temp_dir::TempDir::new().unwrap();
    let mut entries = ["one", "two"].map(|dst| {
        serde_json::json!({
            "url":repo.path(), "rev":"main", "src":"src", "dst":dst
        })
    });
    let config = dir.path().join(".gitwire_local");
    std::fs::write(&config, serde_json::to_vec(&entries).unwrap()).unwrap();
    assert_eq!(
        cli_json(dir.path(), &["sync", "--local"], 0)["status"],
        "success"
    );
    let check = |code| cli_json(dir.path(), &["check", "--local"], code)["status"].clone();
    assert_eq!(check(0), "success");
    let file = dir.path().join("two/file");
    std::fs::remove_file(&file).unwrap();
    assert_eq!(check(1), "difference");
    std::fs::write(&file, "changed").unwrap();
    assert_eq!(check(1), "difference");
    std::fs::write(&file, "first").unwrap();
    std::fs::write(dir.path().join("two/extra"), "extra").unwrap();
    assert_eq!(check(1), "difference");
    entries[0]["url"] = serde_json::json!(dir.path().join("missing"));
    std::fs::write(&config, serde_json::to_vec(&entries).unwrap()).unwrap();
    assert_eq!(check(2), "error");
}

#[test]
fn sync_preserves_existing_destination_when_source_is_missing() {
    let repo = upstream();
    let dir = temp_dir::TempDir::new().unwrap();
    let config = serde_json::json!([{"url":repo.path(), "rev":"main","src":"missing","dst":"dst"}]);
    std::fs::write(dir.path().join(".gitwire_local"), config.to_string()).unwrap();
    std::fs::create_dir(dir.path().join("dst")).unwrap();
    let file = dir.path().join("dst/local");
    std::fs::write(&file, "keep").unwrap();
    cli_json(dir.path(), &["sync", "--local"], 2);
    assert_eq!(std::fs::read_to_string(file).unwrap(), "keep");
}

#[test]
fn subdirectory_uses_repository_config_and_local_flag_uses_current_directory() {
    let repo = upstream();
    let nested = repo.path().join("src");
    local_config(repo.path(), repo.path(), "main");
    std::fs::rename(
        repo.path().join(".gitwire_local"),
        repo.path().join(".gitwire"),
    )
    .unwrap();
    assert_eq!(cli_json(&nested, &["list"], 0)[0]["rev"], "main");
    for args in [
        vec!["check", "--local"],
        vec!["check", "--local", "--name", "missing"],
    ] {
        cli_json(&nested, &args, 2);
    }
    local_config(&nested, repo.path(), "other");
    assert_eq!(cli_json(&nested, &["-l", "list"], 0)[0]["rev"], "other");
    local_config(&nested, repo.path(), "main");
    std::fs::create_dir(nested.join("vendor")).unwrap();
    cli_json(&nested, &["sync", "--local", "--name", "missing"], 2);
    assert!(!nested.join("vendor/src").exists());
}

#[test]
fn help_documents_commands_and_local_flags() {
    for command in ["sync", "check", "list", "validate", "lock", "update"] {
        let output = std::process::Command::new(BIN)
            .args([command, "--help"])
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(
            String::from_utf8(output.stdout)
                .unwrap()
                .contains("--local"),
            "{command}"
        );
    }
    for command in ["direct-sync", "direct-check"] {
        let output = std::process::Command::new(BIN)
            .args([command, "--help"])
            .output()
            .unwrap();
        assert!(output.status.success());
        let help = String::from_utf8(output.stdout).unwrap();
        assert!(!help.contains("--local"));
        assert!(!help.contains("--name"));
        assert!(!help.contains("--target"));
        assert!(help.contains("--mtd"));
        for option in ["--url", "--rev", "--src", "--dst"] {
            assert!(help.contains(option));
        }
    }
}

#[test]
fn direct_commands_reject_local_before_or_after_the_command() {
    for command in ["direct-sync", "direct-check"] {
        for flag in ["--local", "-l"] {
            for args in [[command, flag], [flag, command]] {
                let output = std::process::Command::new(BIN)
                    .args(args)
                    .args([
                        "--url", "unused", "--rev", "main", "--src", "src", "--dst", "dst",
                        "--format", "json",
                    ])
                    .output()
                    .unwrap();
                assert_eq!(output.status.code(), Some(2), "{args:?}");
                assert!(output.stdout.is_empty(), "{args:?}");
                assert!(
                    String::from_utf8(output.stderr).unwrap().contains(flag),
                    "{args:?}"
                );
            }
        }
    }
}

#[test]
fn management_commands_select_an_exact_name_and_preserve_other_entries() {
    let repo = upstream();
    let dir = temp_dir::TempDir::new().unwrap();
    let file = dir.path().join(".gitwire_local");
    let other = serde_json::json!({"name":"app-extra","rev":"missing","src":"src","dst":"other","url":"unavailable","notes":"keep"});
    let app =
        serde_json::json!({"name":"app","rev":"main","src":"src","dst":"app","url":repo.path()});
    std::fs::write(&file, serde_json::json!([other, app]).to_string()).unwrap();
    let listed = cli_json(dir.path(), &["list", "--local", "--target", "app"], 0);
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["name"], "app");
    assert_eq!(
        cli_json(dir.path(), &["validate", "--local", "-n", "app"], 0)["items"],
        1
    );
    for (command, flag) in [("lock", "--name"), ("update", "-t")] {
        assert_eq!(
            cli_json(dir.path(), &[command, "--local", flag, "app"], 0)["changed"],
            1
        );
        let entries: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(entries[0], other);
        assert_eq!(
            entries[1]["rev"],
            run_git(repo.path(), &["rev-parse", "HEAD"])
        );
        assert_eq!(entries[1]["track"], "main");
        run_git(repo.path(), &["commit", "--allow-empty", "-m", "advance"]);
    }
    let original = std::fs::read(&file).unwrap();
    for command in ["list", "validate", "lock", "update"] {
        assert_eq!(
            cli_json(dir.path(), &[command, "--local", "--name", "absent"], 2)["status"],
            "error"
        );
        assert_eq!(std::fs::read(&file).unwrap(), original);
    }
}

#[test]
fn single_files_sync_and_check_with_every_method_and_command_style() {
    let repo = upstream();
    for method in ["shallow", "shallow_no_sparse", "partial"] {
        for direct in [false, true] {
            let dir = temp_dir::TempDir::new().unwrap();
            let url = repo.path().to_str().unwrap();
            let config = serde_json::json!([{
                "url":url, "rev":"main", "src":"src/file",
                "dst":"nested/renamed", "mtd":method
            }]);
            std::fs::write(dir.path().join(".gitwire_local"), config.to_string()).unwrap();
            let run = |check: bool, code| {
                if direct {
                    cli_json(dir.path(), &[
                        if check { "direct-check" } else { "direct-sync" },
                        "--url", url, "--rev", "main", "--src", "src/file",
                        "--dst", "nested/renamed", "--mtd", method,
                    ], code)
                } else {
                    cli_json(dir.path(), &[if check { "check" } else { "sync" }, "--local"], code)
                }
            };
            run(true, 1);
            run(false, 0);
            let dest = dir.path().join("nested/renamed");
            assert_eq!(std::fs::read(&dest).unwrap(), b"first");
            run(true, 0);
            std::fs::write(&dest, b"\0different\xff").unwrap();
            run(true, 1);
            run(false, 0);
            run(true, 0);
            std::fs::remove_file(&dest).unwrap();
            std::fs::create_dir(&dest).unwrap();
            std::fs::write(dest.join("keep"), "keep").unwrap();
            run(true, 1);
            run(false, 2);
            assert_eq!(std::fs::read(dest.join("keep")).unwrap(), b"keep");
        }
    }
}

#[test]
fn direct_commands_reject_target_selection_before_and_after_subcommand() {
    for command in ["direct-sync", "direct-check"] {
        for flag in ["--name", "-n", "--target", "-t"] {
            for args in [vec![command, flag, "app"], vec![flag, "app", command]] {
                let output = std::process::Command::new(BIN)
                    .args(&args)
                    .args(["--url", "unused", "--rev", "main", "--src", "src", "--dst", "dst"])
                    .output().unwrap();
                assert_eq!(output.status.code(), Some(2), "{args:?}");
                assert!(output.stdout.is_empty());
                assert!(String::from_utf8_lossy(&output.stderr).contains(flag));
            }
        }
    }
}

// Snapshot names and bytes to prove previews never alter the destination or config.
fn tree_contents(root: &std::path::Path) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
    fn walk(root: &std::path::Path, dir: &std::path::Path,
        entries: &mut std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                entries.insert(path.strip_prefix(root).unwrap().to_path_buf(), Vec::new());
                walk(root, &path, entries);
            } else {
                entries.insert(path.strip_prefix(root).unwrap().to_path_buf(), std::fs::read(&path).unwrap());
            }
        }
    }
    let mut entries = std::collections::BTreeMap::new();
    walk(root, root, &mut entries);
    entries
}

#[test]
fn check_diff_reports_changed_added_removed_and_binary_files_without_writes() {
    let repo = upstream();
    std::fs::write(repo.path().join("src/added"), "new line\n").unwrap();
    std::fs::write(repo.path().join("src/binary"), b"\0new\xff").unwrap();
    run_git(repo.path(), &["add", "."]);
    run_git(repo.path(), &["commit", "-m", "add files"]);
    let dir = temp_dir::TempDir::new().unwrap();
    local_config(dir.path(), repo.path(), "main");
    let dest = dir.path().join("vendor/src");
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join("file"), "old line\n").unwrap();
    std::fs::write(dest.join("extra"), "remove line\n").unwrap();
    std::fs::write(dest.join("binary"), b"\0old\xff").unwrap();
    let before = tree_contents(dir.path());
    let regular = cli_json(dir.path(), &["check", "--local"], 1);
    assert!(regular.get("previews").is_none());
    let result = cli_json(dir.path(), &["check", "--local", "--diff"], 1);
    let diff = result["previews"][0]["diff"].as_str().unwrap();
    for expected in ["@@", "-old line", "+first", "+new line", "-remove line", "Binary files", "before/target/file", "after/target/file"] {
        assert!(diff.contains(expected), "missing {expected}: {diff}");
    }
    assert!(!diff.contains("git-wire-"));
    let output = std::process::Command::new(BIN).current_dir(dir.path())
        .args(["check", "--local", "--diff", "--no-color"]).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains(diff));
    assert!(!text.contains('\u{1b}'));
    assert_eq!(tree_contents(dir.path()), before);
    cli_json(dir.path(), &["sync", "--local"], 0);
    let equal = cli_json(dir.path(), &["check", "--local", "--diff"], 0);
    assert_eq!(equal["previews"][0]["diff"], "");
}

#[test]
fn direct_previews_handle_single_files_missing_destinations_and_type_conflicts() {
    let repo = upstream();
    let dir = temp_dir::TempDir::new().unwrap();
    let run = |command, option, code| cli_json(dir.path(), &[
        command, "--url", repo.path().to_str().unwrap(), "--rev", "main",
        "--src", "src/file", "--dst", "nested/file", option,
    ], code);
    let initial = tree_contents(dir.path());
    let plan = run("direct-sync", "--dry-run", 0);
    assert_eq!(plan["previews"][0]["actions"][0]["action"], "create_directory");
    assert_eq!(plan["previews"][0]["actions"][1]["action"], "create_file");
    let missing = run("direct-check", "--diff", 1);
    assert!(missing["previews"][0]["diff"].as_str().unwrap().contains("+first"));
    assert_eq!(tree_contents(dir.path()), initial);
    std::fs::create_dir(dir.path().join("nested")).unwrap();
    std::fs::write(dir.path().join("nested/file"), "old\n").unwrap();
    let before = tree_contents(dir.path());
    let plan = run("direct-sync", "--dry-run", 0);
    assert_eq!(plan["previews"][0]["actions"][0]["action"], "overwrite");
    let diff = run("direct-check", "--diff", 1);
    assert!(diff["previews"][0]["diff"].as_str().unwrap().contains("-old"));
    assert_eq!(tree_contents(dir.path()), before);
    std::fs::remove_file(dir.path().join("nested/file")).unwrap();
    std::fs::create_dir(dir.path().join("nested/file")).unwrap();
    std::fs::write(dir.path().join("nested/file/keep"), "keep\n").unwrap();
    let before = tree_contents(dir.path());
    run("direct-sync", "--dry-run", 2);
    let conflict = run("direct-check", "--diff", 1);
    let diff = conflict["previews"][0]["diff"].as_str().unwrap();
    assert!(diff.contains("-keep") && diff.contains("+first"));
    assert_eq!(tree_contents(dir.path()), before);
}

#[test]
fn dry_run_lists_directory_replacement_and_preserves_every_file() {
    let repo = upstream();
    let dir = temp_dir::TempDir::new().unwrap();
    local_config(dir.path(), repo.path(), "main");
    let dest = dir.path().join("vendor/src");
    std::fs::create_dir_all(dest.join("extra-dir")).unwrap();
    std::fs::write(dest.join("file"), "old\n").unwrap();
    std::fs::write(dest.join("extra-dir/local"), "keep\n").unwrap();
    let before = tree_contents(dir.path());
    let result = cli_json(dir.path(), &["sync", "--local", "--dry-run"], 0);
    let actions = result["previews"][0]["actions"].as_array().unwrap();
    let contains = |action, path: &std::path::Path| actions.iter()
        .any(|a| a["action"] == action && a["path"] == path.canonicalize().unwrap().to_str().unwrap());
    assert!(contains("remove", &dest.join("extra-dir/local")), "destination: {dest:?}; actions: {actions:?}");
    assert!(contains("remove", &dest.join("file")));
    assert!(contains("remove", &dest));
    assert!(contains("create_directory", &dest));
    assert!(contains("create_file", &dest.join("file")));
    let text = std::process::Command::new(BIN).current_dir(dir.path())
        .args(["sync", "--local", "--dry-run", "--no-color"]).output().unwrap();
    assert!(text.status.success());
    assert!(String::from_utf8(text.stdout).unwrap().contains("remove "));
    assert_eq!(tree_contents(dir.path()), before);
    // Unavailable upstreams remain errors, without destination changes.
    local_config(dir.path(), &dir.path().join("missing-repo"), "main");
    let before = tree_contents(dir.path());
    cli_json(dir.path(), &["sync", "--local", "--dry-run"], 2);
    assert_eq!(tree_contents(dir.path()), before);
}

#[test]
fn previews_respect_target_selection_and_have_stable_parallel_order() {
    let repo = upstream();
    let dir = temp_dir::TempDir::new().unwrap();
    let entries: Vec<_> = ["z", "a"].into_iter().map(|name| serde_json::json!({
        "name": name, "url": repo.path(), "rev":"main", "src":"src/file", "dst":name
    })).collect();
    std::fs::write(dir.path().join(".gitwire_local"), serde_json::to_vec(&entries).unwrap()).unwrap();
    let before = tree_contents(dir.path());
    for (command, flag, code) in [("sync", "--dry-run", 0), ("check", "--diff", 1)] {
        let all = cli_json(dir.path(), &[command, "--local", flag], code);
        assert_eq!(all["previews"][0]["name"], "a");
        assert_eq!(all["previews"][1]["name"], "z");
        let selected = cli_json(dir.path(), &[command, "--local", flag, "--name", "z", "--singlethread"], code);
        assert_eq!(selected["previews"].as_array().unwrap().len(), 1);
        assert_eq!(selected["previews"][0]["name"], "z");
    }
    assert_eq!(tree_contents(dir.path()), before);
}

#[test]
fn preview_flags_are_scoped_to_their_operations() {
    for (command, valid, invalid) in [
        ("sync", "--dry-run", "--diff"), ("check", "--diff", "--dry-run"),
        ("direct-sync", "--dry-run", "--diff"), ("direct-check", "--diff", "--dry-run"),
    ] {
        let output = std::process::Command::new(BIN).args([command, "--help"]).output().unwrap();
        assert!(output.status.success());
        let help = String::from_utf8(output.stdout).unwrap();
        assert!(help.contains(valid));
        assert!(!help.contains(invalid));
        let output = std::process::Command::new(BIN).args([command, invalid]).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
    }
    for command in ["list", "validate", "lock", "update"] {
        for flag in ["--diff", "--dry-run"] {
            let output = std::process::Command::new(BIN).args([command, flag]).output().unwrap();
            assert_eq!(output.status.code(), Some(2));
        }
    }
}

#[test]
fn directory_dry_run_previews_missing_parents_and_rejects_invalid_paths() {
    let repo = upstream();
    let dir = temp_dir::TempDir::new().unwrap();
    local_config(dir.path(), repo.path(), "main");
    let before = tree_contents(dir.path());
    let result = cli_json(dir.path(), &["sync", "--local", "--dry-run"], 0);
    let actions = result["previews"][0]["actions"].as_array().unwrap();
    let parent = dir.path().canonicalize().unwrap().join("vendor");
    assert_eq!(actions[0]["action"], "create_directory");
    assert_eq!(actions[0]["path"], parent.to_str().unwrap());
    assert_eq!(tree_contents(dir.path()), before);
    cli_json(dir.path(), &["sync", "--local"], 0);
    assert_eq!(std::fs::read(dir.path().join("vendor/src/file")).unwrap(), b"first");
    std::fs::remove_dir_all(dir.path().join("vendor")).unwrap();
    std::fs::write(dir.path().join("vendor"), "blocking parent").unwrap();
    let before = tree_contents(dir.path());
    cli_json(dir.path(), &["sync", "--local", "--dry-run"], 2);
    assert_eq!(tree_contents(dir.path()), before);
    let config = serde_json::json!([{
        "url":repo.path(), "rev":"main", "src":"missing", "dst":"vendor",
        "mtd":"shallow_no_sparse"
    }]);
    std::fs::write(dir.path().join(".gitwire_local"), config.to_string()).unwrap();
    let before = tree_contents(dir.path());
    cli_json(dir.path(), &["sync", "--local", "--dry-run"], 2);
    assert_eq!(tree_contents(dir.path()), before);
}

#[cfg(unix)]
#[test]
fn directory_dry_run_matches_sync_for_source_symlinks() {
    let repo = upstream();
    std::fs::create_dir(repo.path().join("shared")).unwrap();
    std::fs::write(repo.path().join("shared/value"), "linked content").unwrap();
    std::os::unix::fs::symlink("../shared", repo.path().join("src/link")).unwrap();
    run_git(repo.path(), &["add", "."]);
    run_git(repo.path(), &["commit", "-m", "add directory link"]);
    let dir = temp_dir::TempDir::new().unwrap();
    let args = ["direct-sync", "--url", repo.path().to_str().unwrap(), "--rev", "main",
        "--src", "src", "--dst", "dest", "--mtd", "shallow_no_sparse"];
    let before = tree_contents(dir.path());
    let mut preview_args = args.to_vec();
    preview_args.push("--dry-run");
    let result = cli_json(dir.path(), &preview_args, 0);
    let actions = result["previews"][0]["actions"].as_array().unwrap();
    assert!(actions.iter().any(|a| a["action"] == "create_file"
        && a["path"].as_str().unwrap().ends_with("/dest/link/value")));
    assert_eq!(tree_contents(dir.path()), before);
    cli_json(dir.path(), &args, 0);
    assert_eq!(std::fs::read(dir.path().join("dest/link/value")).unwrap(), b"linked content");
}

#[test]
fn dry_run_rejects_overlapping_selected_destinations() {
    let repo = upstream();
    let dir = temp_dir::TempDir::new().unwrap();
    for second in ["/nested", "/nested/file"] {
        let config: Vec<_> = [("first", "nested"), ("second", second)].into_iter()
            .map(|(name, dst)| serde_json::json!({
                "name": name, "url": repo.path(), "rev": "main", "src": "src/file", "dst": dst
            })).collect();
        std::fs::write(dir.path().join(".gitwire_local"), serde_json::to_vec(&config).unwrap()).unwrap();
        let before = tree_contents(dir.path());
        for mode in [vec![], vec!["--singlethread"]] {
            let mut args = vec!["sync", "--dry-run", "--local"];
            args.extend(mode);
            let result = cli_json(dir.path(), &args, 2);
            assert!(result["message"].as_str().unwrap().contains("nested"));
            assert_eq!(result["previews"], serde_json::json!([]));
        }
        cli_json(dir.path(), &["sync", "--dry-run", "--local", "--name", "first"], 0);
        assert_eq!(tree_contents(dir.path()), before);
    }
}

#[cfg(unix)]
#[test]
fn single_file_diff_compares_symlink_target_contents() {
    let repo = upstream();
    std::os::unix::fs::symlink("file", repo.path().join("src/link")).unwrap();
    run_git(repo.path(), &["add", "."]);
    run_git(repo.path(), &["commit", "-m", "add file link"]);
    let dir = temp_dir::TempDir::new().unwrap();
    std::fs::write(dir.path().join("file"), "old").unwrap();
    std::os::unix::fs::symlink("file", dir.path().join("link")).unwrap();
    let result = cli_json(dir.path(), &["direct-check", "--diff", "--url",
        repo.path().to_str().unwrap(), "--rev", "main", "--src", "src/link",
        "--dst", "link", "--mtd", "shallow_no_sparse"], 1);
    let diff = result["previews"][0]["diff"].as_str().unwrap();
    assert!(diff.contains("-old") && diff.contains("+first"), "{diff}");
}

fn set_exclude(dir: &std::path::Path, patterns: serde_json::Value) {
    let path = dir.join(".gitwire_local");
    let mut config: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    config[0]["exclude"] = patterns;
    std::fs::write(path, serde_json::to_vec(&config).unwrap()).unwrap();
}

#[test]
fn exclusions_preserve_local_files_and_filter_check_diff_and_dry_run() {
    let repo = upstream();
    for directory in ["src/nested", "src/ignored"] {
        std::fs::create_dir_all(repo.path().join(directory)).unwrap();
    }
    for file in ["src/root.test.rs", "src/nested/unit.test.rs", "src/README.md", "src/ignored/remote", "src/nested/keep.rs"] {
        std::fs::write(repo.path().join(file), "upstream\n").unwrap();
    }
    run_git(repo.path(), &["add", "."]);
    run_git(repo.path(), &["commit", "-m", "excluded files"]);
    let dir = temp_dir::TempDir::new().unwrap();
    local_config(dir.path(), repo.path(), "main");
    set_exclude(dir.path(), serde_json::json!(["**/*.test.rs", "README.md", "ignored"]));
    let dest = dir.path().join("vendor/src");
    for directory in ["nested", "ignored", "local-only"] {
        std::fs::create_dir_all(dest.join(directory)).unwrap();
    }
    for file in ["README.md", "nested/unit.test.rs", "ignored/local", "local-only/own.test.rs"] {
        std::fs::write(dest.join(file), "local\n").unwrap();
    }
    std::fs::write(dest.join("stale"), "stale\n").unwrap();
    std::fs::write(dest.join("file"), "old\n").unwrap();
    let before = tree_contents(dir.path());
    let diff = cli_json(dir.path(), &["check", "--local", "--diff"], 1);
    let diff = diff["previews"][0]["diff"].as_str().unwrap();
    assert!(diff.contains("-old") && diff.contains("+first") && diff.contains("stale"));
    assert!(!diff.contains("test.rs") && !diff.contains("README.md") && !diff.contains("ignored"));
    let preview = cli_json(dir.path(), &["sync", "--local", "--dry-run"], 0);
    for action in preview["previews"][0]["actions"].as_array().unwrap() {
        let path = action["path"].as_str().unwrap();
        assert!(!path.ends_with("test.rs") && !path.ends_with("README.md") && !path.contains("/ignored"));
        assert_ne!(path, dest.join("local-only").to_str().unwrap());
    }
    assert_eq!(tree_contents(dir.path()), before);
    cli_json(dir.path(), &["sync", "--local"], 0);
    for file in ["README.md", "nested/unit.test.rs", "ignored/local", "local-only/own.test.rs"] {
        assert_eq!(std::fs::read_to_string(dest.join(file)).unwrap(), "local\n");
    }
    assert!(!dest.join("root.test.rs").exists());
    assert!(!dest.join("ignored/remote").exists());
    assert!(!dest.join("stale").exists());
    assert_eq!(std::fs::read_to_string(dest.join("nested/keep.rs")).unwrap(), "upstream\n");
    cli_json(dir.path(), &["check", "--local"], 0);
    let equal = cli_json(dir.path(), &["check", "--local", "--diff"], 0);
    assert_eq!(equal["previews"][0]["diff"], "");
    cli_json(dir.path(), &["sync", "--local"], 0);
    assert_eq!(std::fs::read_to_string(dest.join("README.md")).unwrap(), "local\n");
}

#[test]
fn exclusions_validate_patterns_and_json_types_offline() {
    let dir = temp_dir::TempDir::new().unwrap();
    local_config(dir.path(), std::path::Path::new("/unused"), "main");
    for invalid in [serde_json::json!(["["]), serde_json::json!("*.rs"), serde_json::json!([1]), serde_json::Value::Null] {
        set_exclude(dir.path(), invalid);
        cli_json(dir.path(), &["validate", "--local"], 2);
    }
    for valid in [serde_json::json!([]), serde_json::json!(["**/*.test.rs", "README.md"])] {
        set_exclude(dir.path(), valid.clone());
        cli_json(dir.path(), &["validate", "--local"], 0);
        let listed = cli_json(dir.path(), &["list", "--local"], 0);
        if !valid.as_array().unwrap().is_empty() { assert_eq!(listed[0]["exclude"], valid); }
    }
}

#[test]
fn exclusions_handle_type_replacements_and_reject_loss_of_protected_descendants() {
    let repo = upstream();
    std::fs::create_dir_all(repo.path().join("src/sub")).unwrap();
    std::fs::write(repo.path().join("src/sub/new"), "new").unwrap();
    run_git(repo.path(), &["add", "."]);
    run_git(repo.path(), &["commit", "-m", "subdirectory"]);
    let dir = temp_dir::TempDir::new().unwrap();
    local_config(dir.path(), repo.path(), "main");
    set_exclude(dir.path(), serde_json::json!(["**/*.local"]));
    let dest = dir.path().join("vendor/src");
    std::fs::create_dir_all(dest.join("file")).unwrap();
    std::fs::write(dest.join("file/keep.local"), "protected").unwrap();
    std::fs::write(dest.join("sub"), "old file").unwrap();
    std::fs::write(dest.join("stale"), "old").unwrap();
    let before = tree_contents(dir.path());
    cli_json(dir.path(), &["sync", "--local", "--dry-run"], 2);
    cli_json(dir.path(), &["sync", "--local"], 2);
    assert_eq!(tree_contents(dir.path()), before);
    std::fs::remove_file(dest.join("file/keep.local")).unwrap();
    cli_json(dir.path(), &["sync", "--local", "--dry-run"], 0);
    cli_json(dir.path(), &["sync", "--local"], 0);
    assert_eq!(std::fs::read_to_string(dest.join("file")).unwrap(), "first");
    assert_eq!(std::fs::read_to_string(dest.join("sub/new")).unwrap(), "new");
    assert!(!dest.join("stale").exists());
    cli_json(dir.path(), &["check", "--local"], 0);
}

#[test]
fn exclusions_skip_single_file_using_source_name_even_when_destination_is_renamed() {
    let repo = upstream();
    let dir = temp_dir::TempDir::new().unwrap();
    let config = serde_json::json!([{
        "url":repo.path(), "rev":"main", "src":"src/file", "dst":"nested/renamed",
        "exclude":["file"]
    }]);
    std::fs::write(dir.path().join(".gitwire_local"), serde_json::to_vec(&config).unwrap()).unwrap();
    let before = tree_contents(dir.path());
    let preview = cli_json(dir.path(), &["sync", "--local", "--dry-run"], 0);
    assert!(preview["previews"][0]["actions"].as_array().unwrap().is_empty());
    cli_json(dir.path(), &["sync", "--local"], 0);
    cli_json(dir.path(), &["check", "--local"], 0);
    assert_eq!(cli_json(dir.path(), &["check", "--local", "--diff"], 0)["previews"][0]["diff"], "");
    assert_eq!(tree_contents(dir.path()), before);
    std::fs::create_dir_all(dir.path().join("nested")).unwrap();
    std::fs::write(dir.path().join("nested/renamed"), "local").unwrap();
    cli_json(dir.path(), &["sync", "--local"], 0);
    assert_eq!(std::fs::read_to_string(dir.path().join("nested/renamed")).unwrap(), "local");
}

#[cfg(unix)]
#[test]
fn exclusions_do_not_follow_destination_symlinks() {
    let repo = upstream();
    std::fs::create_dir(repo.path().join("src/sub")).unwrap();
    std::fs::write(repo.path().join("src/sub/new"), "new").unwrap();
    run_git(repo.path(), &["add", "."]);
    run_git(repo.path(), &["commit", "-m", "directory"]);
    let dir = temp_dir::TempDir::new().unwrap();
    let outside = temp_dir::TempDir::new().unwrap();
    std::fs::write(outside.path().join("keep"), "outside").unwrap();
    local_config(dir.path(), repo.path(), "main");
    set_exclude(dir.path(), serde_json::json!(["local"]));
    let dest = dir.path().join("vendor/src");
    std::fs::create_dir_all(&dest).unwrap();
    for name in ["local", "sub"] {
        std::os::unix::fs::symlink(outside.path(), dest.join(name)).unwrap();
    }
    cli_json(dir.path(), &["sync", "--local", "--dry-run"], 0);
    cli_json(dir.path(), &["sync", "--local"], 0);
    assert_eq!(std::fs::read_link(dest.join("local")).unwrap(), outside.path());
    assert!(!std::fs::symlink_metadata(dest.join("sub")).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read_to_string(dest.join("sub/new")).unwrap(), "new");
    assert_eq!(std::fs::read_to_string(outside.path().join("keep")).unwrap(), "outside");
    assert!(!outside.path().join("new").exists());
    cli_json(dir.path(), &["check", "--local", "--diff"], 0);
}

#[test]
fn repeated_selectors_accumulate_across_cli_levels_in_config_order() {
    let dir = temp_dir::TempDir::new().unwrap();
    let entries = [Some("one"), Some("two"), Some("one-extra"), None].map(|name| {
        serde_json::json!({"name":name,"url":"unused","rev":"main","src":"src","dst":"dst"})
    });
    std::fs::write(dir.path().join(".gitwire_local"), serde_json::to_vec(&entries).unwrap()).unwrap();
    let result = cli_json(dir.path(), &["-l", "-n", "two", "-n", "one", "list", "-t", "two", "--target", "one"], 0);
    assert_eq!(result.as_array().unwrap().len(), 2);
    assert_eq!(result[0]["name"], "one");
    assert_eq!(result[1]["name"], "two");
    assert_eq!(cli_json(dir.path(), &["validate", "-l", "-n", "one", "-t", "two"], 0)["items"], 2);
    assert_eq!(cli_json(dir.path(), &["list", "-l"], 0).as_array().unwrap().len(), 4);
}

#[test]
fn explicit_config_paths_use_their_parent_for_sync_and_check() {
    let repo = upstream();
    let dir = temp_dir::TempDir::new().unwrap();
    let configs = dir.path().join("configs");
    std::fs::create_dir(&configs).unwrap();
    let entries = ["one", "two", "other"].map(|name| serde_json::json!({
        "name":name,"url":repo.path(),"rev":"main","src":"src/file","dst":name
    }));
    let file = configs.join("custom.json");
    std::fs::write(&file, serde_json::to_vec(&entries).unwrap()).unwrap();
    cli_json(dir.path(), &["-f", "configs/custom.json", "-n", "two", "sync", "-t", "one", "-n", "one"], 0);
    for name in ["one", "two"] {
        assert_eq!(std::fs::read_to_string(configs.join(name)).unwrap(), "first");
        assert!(!dir.path().join(name).exists());
    }
    assert!(!configs.join("other").exists());
    cli_json(dir.path(), &["check", "--file", file.to_str().unwrap(), "-n", "one", "-t", "two"], 0);
    assert_eq!(cli_json(dir.path(), &["list", "-f", file.to_str().unwrap()], 0).as_array().unwrap().len(), 3);
    assert_eq!(cli_json(dir.path(), &["-f", "configs/custom.json", "validate"], 0)["items"], 3);
}

#[test]
fn unknown_selector_prevents_all_operations_and_writes() {
    let repo = upstream();
    let dir = temp_dir::TempDir::new().unwrap();
    local_config(dir.path(), repo.path(), "main");
    let file = dir.path().join(".gitwire_local");
    let before = tree_contents(dir.path());
    for command in ["sync", "check", "list", "validate", "lock", "update"] {
        let output = std::process::Command::new(BIN).current_dir(dir.path())
            .env("PATH", dir.path())
            .args(["-n", "sample", command, "-f", file.to_str().unwrap(), "-t", "missing", "--format", "json"])
            .output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(result["message"].as_str().unwrap().contains("missing"));
        assert_eq!(tree_contents(dir.path()), before, "{command}");
    }
}

#[test]
fn explicit_config_file_read_errors_are_structured_and_do_not_write() {
    let dir = temp_dir::TempDir::new().unwrap();
    let directory = dir.path().join("config-directory");
    std::fs::create_dir(&directory).unwrap();
    let missing = dir.path().join("missing.json");
    let before = tree_contents(dir.path());

    for path in [&missing, &directory] {
        for command in ["sync", "check", "list", "validate", "lock", "update"] {
            let result = cli_json(dir.path(), &[command, "--file", path.to_str().unwrap()], 2);
            assert!(result["message"].as_str().unwrap().contains("Could not read"), "{command}: {result}");
            assert_eq!(tree_contents(dir.path()), before, "{command}");
        }
    }
}

#[test]
fn explicit_config_revision_changes_preserve_unselected_entries_and_other_files() {
    let repo = upstream();
    let dir = temp_dir::TempDir::new().unwrap();
    let file = dir.path().join("custom.json");
    let other = serde_json::json!({"name":"other","url":"unavailable","rev":"missing","src":"src","dst":"other","extra":[1,2]});
    let mut entries = vec![other.clone()];
    for name in ["one", "two"] {
        entries.push(serde_json::json!({"name":name,"url":repo.path(),"rev":"main","src":"src","dst":name,"extra":{"keep":true}}));
    }
    std::fs::write(&file, serde_json::to_vec(&entries).unwrap()).unwrap();
    for default in [".gitwire", ".gitwire_local"] {
        std::fs::write(dir.path().join(default), "untouched").unwrap();
    }
    for command in ["lock", "update"] {
        let result = cli_json(dir.path(), &["--file", file.to_str().unwrap(), "-t", "two", command, "--name", "one", "-n", "two"], 0);
        assert_eq!(result["changed"], 2);
        let updated: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(updated[0], other);
        for index in [1, 2] {
            assert_eq!(updated[index]["rev"], run_git(repo.path(), &["rev-parse", "HEAD"]));
            assert_eq!(updated[index]["track"], "main");
            assert_eq!(updated[index]["extra"], entries[index]["extra"]);
        }
        for default in [".gitwire", ".gitwire_local"] {
            assert_eq!(std::fs::read_to_string(dir.path().join(default)).unwrap(), "untouched");
        }
        run_git(repo.path(), &["commit", "--allow-empty", "-m", "advance"]);
    }
}

#[test]
fn config_sources_conflict_and_direct_commands_reject_file_options() {
    for command in ["sync", "check", "list", "validate", "lock", "update"] {
        for args in [
            vec!["--local", command, "-f", "unused"],
            vec!["--file", "unused", command, "-l"],
            vec![command, "-l", "-f", "unused"],
            vec!["-l", "-f", "unused", command],
            vec!["-f", "unused", command, "--file", "unused"],
        ] {
            let output = std::process::Command::new(BIN).args(&args).output().unwrap();
            assert_eq!(output.status.code(), Some(2), "{args:?}");
            assert!(output.stdout.is_empty());
            assert!(String::from_utf8_lossy(&output.stderr).contains("cannot be used"), "{output:?}");
        }
        let output = std::process::Command::new(BIN).args([command, "--help"]).output().unwrap();
        assert!(String::from_utf8_lossy(&output.stdout).contains("--file"));
    }
    for command in ["direct-sync", "direct-check"] {
        for flag in ["--file", "-f"] {
            for args in [vec![flag, "unused", command], vec![command, flag, "unused"]] {
                let output = std::process::Command::new(BIN).args(&args)
                    .args(["--url", "unused", "--rev", "main", "--src", "src", "--dst", "dst"])
                    .output().unwrap();
                assert_eq!(output.status.code(), Some(2));
                assert!(output.stdout.is_empty());
                assert!(String::from_utf8_lossy(&output.stderr).contains(flag));
            }
        }
        let output = std::process::Command::new(BIN).args([command, "--help"]).output().unwrap();
        assert!(!String::from_utf8_lossy(&output.stdout).contains("--file"));
    }
}
