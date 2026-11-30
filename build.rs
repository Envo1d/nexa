//! Embeds the reference Nexa icon (assets/icon.ico, copied from the Tauri app) into the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");

    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/icon.ico");
        resource
            .compile()
            .expect("Could not embed the Windows icon resource");
    }
}
