// Lets the app find FFmpeg's shared libraries at run time (macOS/Linux):
// in the FFmpeg build it was linked against during development, and in
// the bundle's Frameworks folder (macOS) or beside the binary when shipped.
fn main() {
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target == "macos" {
        println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
        println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path");
    } else if target == "linux" {
        println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
    }
    if target != "windows" {
        if let Some(dir) = std::env::var_os("FFMPEG_DIR") {
            let lib = std::path::Path::new(&dir).join("lib");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib.display());
        }
    }
}
