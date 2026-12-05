//! The native binary. Everything lives in the `ore_desktop` library, so other hosts (a web build,
//! a packaged Windows library) can start the same app.

#![forbid(unsafe_code)]

fn main() {
    ore_desktop::run();
}
