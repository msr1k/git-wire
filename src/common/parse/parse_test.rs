use super::*;
use temp_dir::TempDir;

const VALID_ITEM_JSON: &str =
    r#"[{"url":"https://example.com/repo","rev":"main","src":"src","dst":"dst"}]"#;
const INVALID_JSON: &str = r#"not valid json"#;
const DOTGIT_SRC_JSON: &str =
    r#"[{"url":"https://example.com","rev":"main","src":".git/hooks","dst":"dst"}]"#;
const PARENT_DIR_SRC_JSON: &str =
    r#"[{"url":"https://example.com","rev":"main","src":"../outside","dst":"dst"}]"#;
const ROOTED_SRC_DST_JSON: &str =
    r#"[{"url":"https://example.com","rev":"main","src":"/src/common","dst":"/vendor/common"}]"#;
const BARE_ROOT_SRC_JSON: &str =
    r#"[{"url":"https://example.com","rev":"main","src":"/","dst":"dst"}]"#;
const BARE_ROOT_DST_JSON: &str =
    r#"[{"url":"https://example.com","rev":"main","src":"src","dst":"/"}]"#;
const DUPLICATE_NAME_JSON: &str = concat!(
    r#"[{"name":"dup","url":"https://example.com","rev":"main","src":"a","dst":"b"},"#,
    r#"{"name":"dup","url":"https://example.com","rev":"main","src":"c","dst":"d"}]"#,
);

fn parse_fixture(contents: &str) -> Result<Vec<Parsed>, Cause<ErrorType>> {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join(".gitwire_local");
    std::fs::write(&file, contents).unwrap();
    load(&ConfigSelection { source: ConfigSource::File(file), names: Vec::new() })
        .map(|config| config.items)
}

#[test]
fn valid_entries_preserve_paths_and_revision() {
    let valid = parse_fixture(VALID_ITEM_JSON).unwrap();
    assert_eq!(valid[0].rev, "main");
    assert_eq!(valid[0].src, "src");
    let rooted = parse_fixture(ROOTED_SRC_DST_JSON).unwrap();
    assert_eq!(rooted[0].src, "/src/common");
    assert_eq!(rooted[0].dst, "/vendor/common");
}

#[test]
fn invalid_entries_report_the_specific_error() {
    assert!(matches!(
        *parse_fixture(INVALID_JSON).unwrap_err(),
        DotGitWireFileParseError
    ));
    assert!(matches!(
        *parse_fixture(DUPLICATE_NAME_JSON).unwrap_err(),
        DotGitWireFileNameNotUniqueError
    ));
    for contents in [
        DOTGIT_SRC_JSON,
        PARENT_DIR_SRC_JSON,
        BARE_ROOT_SRC_JSON,
        BARE_ROOT_DST_JSON,
    ] {
        assert!(
            matches!(
                *parse_fixture(contents).unwrap_err(),
                DotGitWireFileSoundnessError
            ),
            "{contents}"
        );
    }
}

#[test]
fn check_parsed_item_soundness_allows_rooted_subpaths_and_rejects_bare_or_empty() {
    let make = |src: &str, dst: &str| Parsed {
        name: None,
        dsc: None,
        url: "https://example.com/repo".to_string(),
        rev: "main".to_string(),
        src: src.to_string(),
        dst: dst.to_string(),
        mtd: None,
        track: None,
        exclude: Vec::new(),
    };

    assert!(check_parsed_item_soundness(&make(
        "src/common",
        "vendor/common"
    )));
    assert!(check_parsed_item_soundness(&make(
        "/src/common",
        "vendor/common"
    )));
    assert!(check_parsed_item_soundness(&make(
        "src/common",
        "/vendor/common"
    )));
    assert!(check_parsed_item_soundness(&make(
        "/src/common",
        "/vendor/common"
    )));
    assert!(!check_parsed_item_soundness(&make("/", "dst")));
    assert!(!check_parsed_item_soundness(&make("src", "/")));
    assert!(!check_parsed_item_soundness(&make("", "dst")));
    assert!(!check_parsed_item_soundness(&make("src", "")));
}
