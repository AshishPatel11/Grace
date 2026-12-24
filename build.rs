//! Puts the app icon (and the name and version Windows shows) inside grace.exe.
//! Without this, Explorer, the Start menu and the taskbar show Windows' default program icon.

fn main() {
    println!("cargo:rerun-if-changed=assets/grace.rc");
    println!("cargo:rerun-if-changed=assets/logo/grace.ico");
    println!("cargo:rerun-if-changed=assets/grace.manifest");
    // The version is only written in Cargo.toml. The installer reads it back from the file
    // (setup.rs), as four numbers.
    let v = |k: &str| std::env::var(format!("CARGO_PKG_VERSION{k}")).unwrap();
    let macros = [
        format!("GRACE_NUMBERS={},{},{},0", v("_MAJOR"), v("_MINOR"), v("_PATCH")),
        format!("GRACE_VERSION=\"{}\"", v("")),
    ];
    embed_resource::compile("assets/grace.rc", &macros).manifest_optional().unwrap();
}
