#[test]
fn version_matches_package_metadata() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_git-wire"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        concat!("git-wire ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn changelog_preserves_release_order_and_local_option_history() {
    let readme = include_str!("../README.md");
    let mut remaining = readme;
    for version in ["1.10.0", "1.9.0", "1.8.0", "1.7.0", "1.6.0", "1.5.0"] {
        remaining = remaining
            .split_once(&format!("\n- v{version} "))
            .unwrap_or_else(|| panic!("Missing or out of order: {version}"))
            .1;
        if version == "1.6.0" {
            let section = remaining.split("\n- v").next().unwrap();
            assert!(section.contains("`--local`") && section.contains("`-l`"));
        }
    }
}
