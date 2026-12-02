fn main() {
    println!("cargo:rerun-if-env-changed=UNFOLD_UPDATE_REPOSITORY");
    println!("cargo:rerun-if-changed=assets/unfold.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/unfold.ico")
            .set_manifest_file("assets/app.manifest")
            .set("ProductName", "Unfold")
            .set("FileDescription", "Unfold Archive Utility")
            .set("InternalName", "unfold")
            .set("OriginalFilename", "unfold.exe")
            .set("CompanyName", "Unfold")
            .compile()
            .expect("Could not compile Unfold's Windows icon and version resources");
    }
}
