// Integration tests for CLI commands.
//
// These tests run the compiled binary to verify that the subcommands are
// recognised, parse their required arguments correctly, and produce useful
// error messages when arguments are missing.
//

const BIN: &str = env!("CARGO_BIN_EXE_git-wire");

fn run_git(dir: &std::path::Path, args: &[&str]) {
    let output = std::process::Command::new("git").arg("-C").arg(dir).args(args)
        .output().expect("failed to execute git");
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
}

fn local_config(cwd: &std::path::Path, url: &std::path::Path, rev: &str) {
    let config = serde_json::json!([{
        "name":"sample", "dsc":"sample description", "url":url,
        "rev":rev, "src":"src", "dst":"vendor/src", "mtd":"shallow"
    }]);
    std::fs::write(cwd.join(".gitwire_local"), serde_json::to_vec_pretty(&config).unwrap()).unwrap();
}

#[test]
fn list_and_validate_read_local_config_and_list_json_contains_configured_fields() {
    let cwd = temp_dir::TempDir::new().unwrap();
    local_config(cwd.path(), std::path::Path::new("/example/repo"), "main");

    let valid = std::process::Command::new(BIN).current_dir(cwd.path())
        .args(["validate", "--local", "--format", "json"]).output().unwrap();
    assert!(valid.status.success(), "{}", String::from_utf8_lossy(&valid.stderr));
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&valid.stdout).unwrap()["status"], "valid");

    let listed = std::process::Command::new(BIN).current_dir(cwd.path())
        .args(["list", "--local", "--format", "json"]).output().unwrap();
    assert!(listed.status.success(), "{}", String::from_utf8_lossy(&listed.stderr));
    let entries: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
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
    std::fs::write(cwd.path().join(".gitwire_local"), serde_json::to_vec(&vec![entry.clone(), entry]).unwrap()).unwrap();
    let output = std::process::Command::new(BIN).current_dir(cwd.path())
        .args(["validate", "--local", "--format", "json"]).output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()["status"], "error");
}

#[test]
fn lock_pins_remote_ref_and_update_refreshes_tracked_hash() {
    let repo = temp_dir::TempDir::new().unwrap();
    run_git(repo.path(), &["init", "-b", "main"]);
    run_git(repo.path(), &["config", "user.email", "test@example.com"]);
    run_git(repo.path(), &["config", "user.name", "Git Wire Test"]);
    std::fs::create_dir_all(repo.path().join("src")).unwrap();
    std::fs::write(repo.path().join("src/file"), "first").unwrap();
    run_git(repo.path(), &["add", "."]);
    run_git(repo.path(), &["commit", "-m", "first"]);
    let config_dir = temp_dir::TempDir::new().unwrap();
    local_config(config_dir.path(), repo.path(), "main");

    let lock = std::process::Command::new(BIN).current_dir(config_dir.path()).args(["lock", "--local"]).output().unwrap();
    assert!(lock.status.success(), "{}", String::from_utf8_lossy(&lock.stderr));
    let pinned: serde_json::Value = serde_json::from_slice(&std::fs::read(config_dir.path().join(".gitwire_local")).unwrap()).unwrap();
    let first_hash = pinned[0]["rev"].as_str().unwrap().to_owned();
    assert_eq!(first_hash.len(), 40);
    assert_eq!(pinned[0]["track"], "main");

    std::fs::write(repo.path().join("src/file"), "second").unwrap();
    run_git(repo.path(), &["add", "."]);
    run_git(repo.path(), &["commit", "-m", "second"]);
    let update = std::process::Command::new(BIN).current_dir(config_dir.path()).args(["update", "--local"]).output().unwrap();
    assert!(update.status.success(), "{}", String::from_utf8_lossy(&update.stderr));
    let updated: serde_json::Value = serde_json::from_slice(&std::fs::read(config_dir.path().join(".gitwire_local")).unwrap()).unwrap();
    assert_ne!(updated[0]["rev"].as_str().unwrap(), first_hash);
    assert_eq!(updated[0]["track"], "main");
}

// --- direct-sync: subcommand is recognised ---

#[test]
fn direct_sync_without_args_reports_missing_args_not_unknown_subcommand() {
    // Given: direct-sync called without any required arguments
    let output = std::process::Command::new(BIN)
        .args(["direct-sync"])
        .output()
        .expect("failed to run binary");

    // Then: the binary exits with an error about missing arguments, not
    //       "unrecognized subcommand" (which would mean the command was never added)
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        !stderr.contains("unrecognized subcommand"),
        "unexpected 'unrecognized subcommand' in stderr: {stderr}"
    );
}

// --- direct-sync: --help shows all four required args ---

#[test]
fn direct_sync_help_lists_url_rev_src_dst_args() {
    // Given: direct-sync --help
    let output = std::process::Command::new(BIN)
        .args(["direct-sync", "--help"])
        .output()
        .expect("failed to run binary");

    // Then: exits 0 and stdout documents all required flags
    assert!(output.status.success(), "direct-sync --help should exit 0");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("--url"),  "help should mention --url\n{stdout}");
    assert!(stdout.contains("--rev"),  "help should mention --rev\n{stdout}");
    assert!(stdout.contains("--src"),  "help should mention --src\n{stdout}");
    assert!(stdout.contains("--dst"),  "help should mention --dst\n{stdout}");
}

// --- direct-sync: each required arg is individually enforced ---

#[test]
fn direct_sync_fails_when_url_is_missing() {
    // Given: direct-sync without --url
    let output = std::process::Command::new(BIN)
        .args(["direct-sync", "--rev", "main", "--src", "src", "--dst", "dst"])
        .output()
        .expect("failed to run binary");

    // Then: non-zero exit
    assert!(!output.status.success());
}

#[test]
fn direct_sync_fails_when_rev_is_missing() {
    // Given: direct-sync without --rev
    let output = std::process::Command::new(BIN)
        .args(["direct-sync", "--url", "https://example.com/r", "--src", "src", "--dst", "dst"])
        .output()
        .expect("failed to run binary");

    assert!(!output.status.success());
}

#[test]
fn direct_sync_fails_when_src_is_missing() {
    // Given: direct-sync without --src
    let output = std::process::Command::new(BIN)
        .args(["direct-sync", "--url", "https://example.com/r", "--rev", "main", "--dst", "dst"])
        .output()
        .expect("failed to run binary");

    assert!(!output.status.success());
}

#[test]
fn direct_sync_fails_when_dst_is_missing() {
    // Given: direct-sync without --dst
    let output = std::process::Command::new(BIN)
        .args(["direct-sync", "--url", "https://example.com/r", "--rev", "main", "--src", "src"])
        .output()
        .expect("failed to run binary");

    assert!(!output.status.success());
}

// --- direct-check: subcommand is recognised ---

#[test]
fn direct_check_without_args_reports_missing_args_not_unknown_subcommand() {
    // Given: direct-check called without any required arguments
    let output = std::process::Command::new(BIN)
        .args(["direct-check"])
        .output()
        .expect("failed to run binary");

    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        !stderr.contains("unrecognized subcommand"),
        "unexpected 'unrecognized subcommand' in stderr: {stderr}"
    );
}

// --- direct-check: --help shows all four required args ---

#[test]
fn direct_check_help_lists_url_rev_src_dst_args() {
    // Given: direct-check --help
    let output = std::process::Command::new(BIN)
        .args(["direct-check", "--help"])
        .output()
        .expect("failed to run binary");

    assert!(output.status.success(), "direct-check --help should exit 0");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("--url"),  "help should mention --url\n{stdout}");
    assert!(stdout.contains("--rev"),  "help should mention --rev\n{stdout}");
    assert!(stdout.contains("--src"),  "help should mention --src\n{stdout}");
    assert!(stdout.contains("--dst"),  "help should mention --dst\n{stdout}");
}

// --- direct-sync / direct-check: --local flag is accepted (global flag) ---

#[test]
fn direct_sync_accepts_local_flag_at_parse_level() {
    // Given: --local is a global flag; it must be accepted with direct-sync
    // even though the implementation ignores it for Target::Direct
    let output = std::process::Command::new(BIN)
        .args(["direct-sync", "--local", "--help"])
        .output()
        .expect("failed to run binary");

    // Then: exits 0 (--local does not cause a parse error for this subcommand)
    assert!(
        output.status.success(),
        "--local should not cause a parse error for direct-sync"
    );
}

#[test]
fn direct_check_accepts_local_flag_at_parse_level() {
    // Given: --local is a global flag; it must be accepted with direct-check
    let output = std::process::Command::new(BIN)
        .args(["direct-check", "--local", "--help"])
        .output()
        .expect("failed to run binary");

    assert!(
        output.status.success(),
        "--local should not cause a parse error for direct-check"
    );
}

// --- sync: --local flag is accepted ---

#[test]
fn sync_help_mentions_local_flag() {
    // Given: sync --help
    let output = std::process::Command::new(BIN)
        .args(["sync", "--help"])
        .output()
        .expect("failed to run binary");

    // Then: exits 0 and help text documents the --local / -l flag
    assert!(output.status.success(), "sync --help should exit 0");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("--local"), "sync --help should mention --local\n{stdout}");
    assert!(stdout.contains("-l"), "sync --help should mention -l\n{stdout}");
}

#[test]
fn sync_accepts_local_flag_at_parse_level() {
    // Given: --local is a global flag; it must be accepted with sync
    let output = std::process::Command::new(BIN)
        .args(["sync", "--local", "--help"])
        .output()
        .expect("failed to run binary");

    // Then: exits 0 (--local does not cause a parse error)
    assert!(
        output.status.success(),
        "--local should not cause a parse error for sync"
    );
}

#[test]
fn sync_accepts_local_short_flag_at_parse_level() {
    // Given: -l is the short form of --local; it must be accepted with sync
    let output = std::process::Command::new(BIN)
        .args(["sync", "-l", "--help"])
        .output()
        .expect("failed to run binary");

    // Then: exits 0 (-l does not cause a parse error)
    assert!(
        output.status.success(),
        "-l should not cause a parse error for sync"
    );
}

// --- check: --local flag is accepted ---

#[test]
fn check_help_mentions_local_flag() {
    // Given: check --help
    let output = std::process::Command::new(BIN)
        .args(["check", "--help"])
        .output()
        .expect("failed to run binary");

    // Then: exits 0 and help text documents the --local / -l flag
    assert!(output.status.success(), "check --help should exit 0");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("--local"), "check --help should mention --local\n{stdout}");
    assert!(stdout.contains("-l"), "check --help should mention -l\n{stdout}");
}

#[test]
fn check_accepts_local_flag_at_parse_level() {
    // Given: --local is a global flag; it must be accepted with check
    let output = std::process::Command::new(BIN)
        .args(["check", "--local", "--help"])
        .output()
        .expect("failed to run binary");

    // Then: exits 0 (--local does not cause a parse error)
    assert!(
        output.status.success(),
        "--local should not cause a parse error for check"
    );
}

#[test]
fn check_accepts_local_short_flag_at_parse_level() {
    // Given: -l is the short form of --local; it must be accepted with check
    let output = std::process::Command::new(BIN)
        .args(["check", "-l", "--help"])
        .output()
        .expect("failed to run binary");

    // Then: exits 0 (-l does not cause a parse error)
    assert!(
        output.status.success(),
        "-l should not cause a parse error for check"
    );
}
