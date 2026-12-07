//! Writes text to the terminal: results to standard output, problems to
//! standard error.

pub fn out(text: &str) {
    print!("{text}");
}

pub fn error(text: &str) {
    eprintln!("{text}");
}
