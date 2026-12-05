//! Spike #269: a stand-in for the `crampet` CLI, packaged next to the app (D55).

fn main() {
    println!("crampet {} (packaging spike)", env!("CARGO_PKG_VERSION"));
}
