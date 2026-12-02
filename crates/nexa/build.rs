//! Embeds the reference Nexa icon (the root assets/icon.ico, copied from the previous app) into the Windows executable.

/// Relative to this package directory, where Cargo runs the build script.
const ICON: &str = "../../assets/icon.ico";

fn main() {
    println!("cargo:rerun-if-changed={ICON}");

    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon(ICON);
        resource
            .compile()
            .expect("Could not embed the Windows icon resource");
    }
}
