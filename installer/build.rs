#[path = "../src/icon.rs"]
mod icon;

use std::path::PathBuf;

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>"#;

fn payload_version(root_toml: &str) -> String {
    let pkg = root_toml.split("[package]").nth(1).unwrap_or("");
    pkg.lines()
        .find_map(|l| l.trim().strip_prefix("version = \"").and_then(|v| v.strip_suffix('"')))
        .unwrap_or("0.0.0")
        .to_string()
}

fn main() {
    println!("cargo:rerun-if-env-changed=PADLOOM_EXE");
    println!("cargo:rerun-if-changed=../Cargo.toml");
    println!("cargo:rerun-if-changed=../src/icon.rs");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));

    // The installer embeds the already-built app. release.ps1 sets PADLOOM_EXE.
    let exe = std::env::var("PADLOOM_EXE").expect("Set PADLOOM_EXE to the built Padloom.exe (release.ps1 does this)");
    println!("cargo:rerun-if-changed={exe}");
    let data = std::fs::read(&exe).unwrap_or_else(|e| panic!("can't read PADLOOM_EXE {exe}: {e}"));
    assert!(data.starts_with(b"MZ"), "PADLOOM_EXE is not an executable");
    std::fs::write(out.join("payload.exe"), &data).expect("write payload");

    let root = std::fs::read_to_string("../Cargo.toml").expect("root Cargo.toml");
    println!("cargo:rustc-env=PAYLOAD_VERSION={}", payload_version(&root));

    let ico_path = out.join("setup.ico");
    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for size in [16u32, 24, 32, 48, 64, 128, 256] {
        let img = ico::IconImage::from_rgba_data(size, size, icon::render(size));
        dir.add_entry(ico::IconDirEntry::encode(&img).expect("encode icon"));
    }
    dir.write(std::fs::File::create(&ico_path).expect("create ico")).expect("write ico");

    let mut res = winresource::WindowsResource::new();
    res.set_icon(ico_path.to_str().expect("utf8"));
    res.set("ProductName", "Padloom Setup");
    res.set("FileDescription", "Padloom installer");
    res.set("CompanyName", "cbevs");
    res.set_manifest(MANIFEST);
    res.compile().expect("compile resources");
}
