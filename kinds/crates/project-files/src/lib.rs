//! Reads text files from disk, telling a missing file apart from one that
//! cannot be read.

use std::io::ErrorKind;
use std::path::Path;

/// The file's text, `Ok(None)` if there is no such file, or the reason it
/// cannot be read.
pub fn read_optional(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

/// The file's text, or the reason it cannot be read.
pub fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_is_none_and_a_present_one_its_text() {
        let dir = std::env::temp_dir().join(format!("project-files-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, "hello").unwrap();
        assert_eq!(read_optional(&file), Ok(Some("hello".into())));
        assert_eq!(read_optional(&dir.join("missing.txt")), Ok(None));
        assert!(
            read(&dir.join("missing.txt"))
                .unwrap_err()
                .contains("missing.txt")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
