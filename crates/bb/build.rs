fn main() {
    // A static SDL2 (`--features bb/bundled`, the Windows CI and portable
    // build) calls the registry API; the sdl2 crate does not link its
    // library itself. As in the Ultima and Times of Lore engines.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rustc-link-lib=advapi32");
    }
}
