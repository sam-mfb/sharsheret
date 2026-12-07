//! Turning rustc's printed item names into plain paths.

/// `name` without type arguments, and with a qualified self type such as
/// `<std::fs::File as std::io::Read>::read` written as the type's own path,
/// `std::fs::File::read`.
pub fn plain_path(name: &str) -> String {
    let unqualified = match name
        .strip_prefix('<')
        .and_then(|rest| split_qualified(rest))
    {
        Some((self_type, rest)) => format!("{self_type}{rest}"),
        None => name.to_string(),
    };
    let mut out = String::new();
    let mut depth = 0usize;
    for c in unqualified.chars() {
        match c {
            '<' => depth += 1,
            '>' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    while out.contains("::::") {
        out = out.replace("::::", "::");
    }
    out.trim_end_matches("::").to_string()
}

/// For the text after a leading `<`, the self type and what follows the
/// matching `>`.
fn split_qualified(rest: &str) -> Option<(&str, &str)> {
    let mut depth = 1usize;
    for (index, c) in rest.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => {
                depth -= 1;
                if depth == 0 {
                    let inner = &rest[..index];
                    let self_type = top_level_as(inner).map_or(inner, |at| &inner[..at]);
                    return Some((self_type.trim(), &rest[index + 1..]));
                }
            }
            _ => {}
        }
    }
    None
}

fn top_level_as(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (index, c) in text.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            ' ' if depth == 0 && text[index..].starts_with(" as ") => return Some(index),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::plain_path;

    #[test]
    fn plain_paths_drop_type_arguments_and_qualified_self_types() {
        assert_eq!(
            plain_path("std::fs::read_to_string"),
            "std::fs::read_to_string"
        );
        assert_eq!(
            plain_path("core::option::Option::<T>::unwrap"),
            "core::option::Option::unwrap"
        );
        assert_eq!(
            plain_path("<std::fs::File as std::io::Read>::read"),
            "std::fs::File::read"
        );
        assert_eq!(
            plain_path("<std::vec::Vec<T, A> as core::clone::Clone>::clone"),
            "std::vec::Vec::clone"
        );
        assert_eq!(plain_path("<[T]>::len"), "[T]::len");
        assert_eq!(
            plain_path("std::io::Write::write_all"),
            "std::io::Write::write_all"
        );
    }
}
