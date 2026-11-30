//! A second program. It shares `supplier` with `app` and does not use `consumer`.

fn main() {
    println!("{}", supplier::helper());
}
