//! Turns a `BuildSelection` into the Cargo flags that select the same build.
//! Several packages are checked together in one Cargo invocation, so Cargo
//! builds each crate they share once, with the features they enable between
//! them.

use project_graph::{BuildSelection, GraphingError};

/// The packages the selection names, in the order given. The target is one
/// package, optionally with one of its targets as `package/kind:name`, or
/// several package names separated by commas.
pub fn packages(selection: &BuildSelection) -> Result<Vec<&str>, GraphingError> {
    let target = selection.target.as_str();
    if !target.contains(',') {
        let package = target
            .split_once('/')
            .map_or(target, |(package, _)| package);
        return Ok(vec![package]);
    }
    let mut packages: Vec<&str> = Vec::new();
    for package in target.split(',') {
        let refuse = |why: &str| GraphingError {
            message: format!("target `{target}`: {why}"),
        };
        if package.is_empty() || package.trim() != package {
            return Err(refuse(
                "each package name in a list must be non-empty, without spaces",
            ));
        }
        if package.contains('/') {
            return Err(refuse(&format!(
                "`{package}`: a list of several targets takes package names only, \
                 since Cargo would apply a `kind:name` target to every package"
            )));
        }
        if packages.contains(&package) {
            return Err(refuse(&format!("`{package}` is named twice")));
        }
        packages.push(package);
    }
    Ok(packages)
}

pub fn cargo_args(selection: &BuildSelection) -> Result<Vec<String>, GraphingError> {
    let mut args: Vec<String> = packages(selection)?
        .into_iter()
        .flat_map(|package| ["-p".to_string(), package.to_string()])
        .collect();
    if !selection.target.contains(',')
        && let Some((_, target)) = selection.target.split_once('/')
    {
        args.extend(target_args(target)?);
    }
    args.extend(configuration_args(&selection.configuration)?);
    Ok(args)
}

fn target_args(target: &str) -> Result<Vec<String>, GraphingError> {
    let invalid = || GraphingError {
        message: format!(
            "target `{target}` is not `kind:name` with kind lib, bin, test, example or bench"
        ),
    };
    let (kind, name) = target.split_once(':').ok_or_else(invalid)?;
    Ok(match kind {
        "lib" => vec!["--lib".to_string()],
        "bin" | "test" | "example" | "bench" if !name.is_empty() => {
            vec![format!("--{kind}"), name.to_string()]
        }
        _ => return Err(invalid()),
    })
}

fn configuration_args(configuration: &str) -> Result<Vec<String>, GraphingError> {
    if configuration.trim() == "default features" {
        return Ok(Vec::new());
    }
    let mut words = configuration.split_whitespace();
    let mut args = Vec::new();
    while let Some(word) = words.next() {
        match word {
            "--no-default-features" | "--all-features" => args.push(word.to_string()),
            "--features" | "--target" => {
                let value = words.next().ok_or_else(|| GraphingError {
                    message: format!("`{word}` needs a value"),
                })?;
                args.extend([word.to_string(), value.to_string()]);
            }
            _ => {
                return Err(GraphingError {
                    message: format!(
                        "configuration `{configuration}`: `{word}` is not `default features` \
                         or one of --features, --no-default-features, --all-features, --target"
                    ),
                });
            }
        }
    }
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn selection(target: &str, configuration: &str) -> BuildSelection {
        BuildSelection {
            root: PathBuf::from("/project"),
            target: target.into(),
            configuration: configuration.into(),
        }
    }

    #[test]
    fn a_package_with_default_features_selects_only_the_package() {
        assert_eq!(
            cargo_args(&selection("app", "default features")).unwrap(),
            ["-p", "app"]
        );
    }

    #[test]
    fn a_target_and_flags_become_cargo_flags() {
        let args = cargo_args(&selection(
            "app/bin:serve",
            "--no-default-features --features tls,metrics --target x86_64-unknown-linux-gnu",
        ))
        .unwrap();
        assert_eq!(
            args,
            [
                "-p",
                "app",
                "--bin",
                "serve",
                "--no-default-features",
                "--features",
                "tls,metrics",
                "--target",
                "x86_64-unknown-linux-gnu"
            ]
        );
        assert_eq!(
            cargo_args(&selection("app/lib:app", "default features")).unwrap()[2],
            "--lib"
        );
    }

    #[test]
    fn several_packages_are_selected_together_with_one_configuration() {
        assert_eq!(
            cargo_args(&selection("tool,app", "--features app/tls")).unwrap(),
            ["-p", "tool", "-p", "app", "--features", "app/tls"]
        );
    }

    #[test]
    fn a_list_of_packages_refuses_kind_targets_repeats_and_empty_names() {
        let refused = |target: &str| {
            cargo_args(&selection(target, "default features"))
                .unwrap_err()
                .message
        };
        assert!(refused("app/bin:app,tool").contains("package names only"));
        assert!(refused("app,tool,app").contains("`app` is named twice"));
        assert!(refused("app,,tool").contains("non-empty"));
        assert!(refused("app, tool").contains("without spaces"));
    }

    #[test]
    fn unknown_flags_and_malformed_targets_are_refused() {
        assert!(cargo_args(&selection("app", "--release")).is_err());
        assert!(cargo_args(&selection("app", "--features")).is_err());
        assert!(cargo_args(&selection("app/binary:x", "default features")).is_err());
        assert!(cargo_args(&selection("app/bin:", "default features")).is_err());
    }
}
