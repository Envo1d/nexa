//! Embeds the reference Nexa icon (src-tauri/icons/icon.ico) into the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=../src-tauri/icons/icon.ico");

    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../src-tauri/icons/icon.ico");
        resource
            .compile()
            .expect("Could not embed the Windows icon resource");
    }
}
