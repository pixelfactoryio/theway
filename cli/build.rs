//! Exports the version of the repository's `package.json` as `THEWAY_VERSION`.

fn main() {
    println!("cargo:rerun-if-changed=../package.json");
    let text = std::fs::read_to_string("../package.json").expect("read ../package.json");
    let json: serde_json::Value = serde_json::from_str(&text).expect("parse ../package.json");
    let version = json["version"]
        .as_str()
        .expect("package.json has a version");
    println!("cargo:rustc-env=THEWAY_VERSION={version}");
}
