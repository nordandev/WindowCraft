// Made by Nordan
//! Same DLL planting protection as the main binary: static imports resolve
//! from System32 only.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
        let mut resource = winresource::WindowsResource::new();
        resource
            .set("ProductName", "WindowCraft")
            .set("FileDescription", "WindowCraft command line")
            .set("CompanyName", "Nordan")
            .set("LegalCopyright", "Copyright (c) 2026 Nordan. MIT License.")
            .set("OriginalFilename", "windowcraft-cli.exe");
        if let Err(error) = resource.compile() {
            println!("cargo:warning=version resource not embedded: {error}");
        }
    }
}
