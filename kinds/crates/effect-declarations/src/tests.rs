use super::*;

const SHIPPED: &str = r#"
[packages.std]
version = "toolchain"
default = "pure"
[packages.std.paths]
"std::fs" = "effect:io"
"std::fs::FileType" = "pure"
"std::time::Instant::now" = "effect:clock"

[packages.reqwest]
default = "effect:network"
"#;

fn shipped() -> Declarations {
    Declarations::parse(SHIPPED, "shipped").unwrap()
}

fn class(d: &Declarations, package: &str, path: &str) -> Classification {
    d.classify(package, path).classification
}

#[test]
fn the_longest_declared_prefix_decides() {
    let d = shipped();
    assert_eq!(
        class(&d, "std", "std::fs::read"),
        Classification::Effect("io".into())
    );
    assert_eq!(
        class(&d, "std", "std::fs::FileType::is_dir"),
        Classification::Pure
    );
    assert_eq!(
        class(&d, "std", "std::time::Instant::now"),
        Classification::Effect("clock".into())
    );
    assert_eq!(
        class(&d, "std", "std::time::Instant::elapsed"),
        Classification::Pure
    );
}

#[test]
fn prefixes_match_whole_segments() {
    let d = shipped();
    assert_eq!(class(&d, "std", "std::fsx::read"), Classification::Pure);
}

#[test]
fn a_package_default_applies_when_no_path_matches() {
    assert_eq!(
        class(&shipped(), "reqwest", "reqwest::get"),
        Classification::Effect("network".into())
    );
}

#[test]
fn an_undeclared_package_is_undetermined() {
    let classified = shipped().classify("rand", "rand::random");
    assert_eq!(classified.classification, Classification::Undetermined);
    assert_eq!(classified.declared_by, None);
}

#[test]
fn an_upper_layer_takes_precedence_and_falls_through_when_silent() {
    let project = Declarations::parse(
        r#"
        [packages.std.paths]
        "std::fs::read" = "pure"
        [packages.rand]
        default = "effect:random"
        "#,
        "project",
    )
    .unwrap();
    let d = project.over(shipped());
    let read = d.classify("std", "std::fs::read");
    assert_eq!(read.classification, Classification::Pure);
    assert_eq!(read.declared_by.as_deref(), Some("project"));
    // The project names std but gives no default and no matching path.
    let write = d.classify("std", "std::fs::write");
    assert_eq!(write.classification, Classification::Effect("io".into()));
    assert_eq!(write.declared_by.as_deref(), Some("shipped"));
    assert_eq!(
        class(&d, "rand", "rand::random"),
        Classification::Effect("random".into())
    );
    assert_eq!(
        d.sources(),
        vec!["project".to_string(), "shipped".to_string()]
    );
}

#[test]
fn versions_are_listed_with_their_source() {
    assert_eq!(
        shipped().versions(),
        vec![DeclaredVersion {
            package: "std".into(),
            version: "toolchain".into(),
            source_label: "shipped".into(),
        }]
    );
}

#[test]
fn malformed_declarations_are_refused_with_their_source() {
    let bad_value = Declarations::parse("[packages.a]\ndefault = \"effectful\"", "f.toml");
    assert!(
        bad_value
            .unwrap_err()
            .to_string()
            .starts_with("f.toml: package a: default")
    );
    let foreign_path =
        Declarations::parse("[packages.a.paths]\n\"b::x\" = \"pure\"", "f.toml").unwrap_err();
    assert!(
        foreign_path
            .message
            .contains("does not start with the package name")
    );
    let empty_category = Declarations::parse("[packages.a]\ndefault = \"effect:\"", "f.toml");
    assert!(empty_category.is_err());
    let unknown_field = Declarations::parse("[packages.a]\ndefualt = \"pure\"", "f.toml");
    assert!(unknown_field.is_err());
}
