fn main() {
    println!("cargo:rerun-if-changed=assets");
    let part = |name: &str| {
        let key = format!("CARGO_PKG_VERSION_{name}");
        format!("VER_{name}={}", std::env::var(key).unwrap())
    };
    embed_resource::compile(
        "assets/app.rc",
        [part("MAJOR"), part("MINOR"), part("PATCH")],
    )
    .manifest_required()
    .unwrap();
}
