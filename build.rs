fn main() {
    println!("cargo:rerun-if-changed=src/detach/macos.c");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new()
            .file("src/detach/macos.c")
            .compile("keyhints_macos");
    }
}
