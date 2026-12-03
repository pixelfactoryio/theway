//! Exports the version of the repository's `package.json` as `THEWAY_VERSION`, checks that the files the dashboard
//! embeds exist, and reruns when `../plugin`, which the binary embeds, changes.

/// The files `src/dashboard/server/page.rs` embeds, relative to this crate: the built client and the two fonts.
const EMBEDDED: [&str; 4] = [
    "../src/dashboard/generated/app.js.txt",
    "../src/dashboard/generated/app.css.txt",
    "../node_modules/@fontsource-variable/geist-mono/files/geist-mono-latin-wght-normal.woff2",
    "../node_modules/@fontsource-variable/inter/files/inter-latin-wght-normal.woff2",
];

/// Fails the build, with Cargo showing the error, when a file the dashboard embeds is missing.
fn main() -> Result<(), String> {
    println!("cargo:rerun-if-changed=../package.json");
    // rust-embed does not track added or removed files; Cargo scans the folder recursively.
    println!("cargo:rerun-if-changed=../plugin");
    let text = std::fs::read_to_string("../package.json").expect("read ../package.json");
    let json: serde_json::Value = serde_json::from_str(&text).expect("parse ../package.json");
    let version = json["version"]
        .as_str()
        .expect("package.json has a version");
    println!("cargo:rustc-env=THEWAY_VERSION={version}");
    for path in EMBEDDED {
        println!("cargo:rerun-if-changed={path}");
        if !std::path::Path::new(path).is_file() {
            return Err(format!("missing {path}: run `bun run build`"));
        }
    }
    Ok(())
}
