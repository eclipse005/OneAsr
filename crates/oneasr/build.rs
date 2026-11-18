fn main() {
    #[cfg(windows)]
    {
        let profile = std::env::var("PROFILE").unwrap_or_default();
        if profile == "release" {
            let target = std::env::var("TARGET").unwrap_or_default();
            if target.contains("msvc") {
                println!("cargo:rustc-link-arg=/SUBSYSTEM:WINDOWS");
            } else if target.contains("windows-gnu") {
                println!("cargo:rustc-link-arg=-Wl,--subsystem,windows");
            }
        }

        let mut res = winresource::WindowsResource::new();

        let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/icons/app-icon.ico");
        if icon.is_file() {
            res.set_icon(icon.to_str().expect("icon path utf-8"));
            if let Err(e) = res.compile() {
                println!("cargo:warning=winresource failed to embed icon: {e}");
            }
        } else {
            println!(
                "cargo:warning=app icon missing at {} — run scripts/gen-app-icon.py",
                icon.display()
            );
        }
        println!("cargo:rerun-if-changed={}", icon.display());
    }
}
