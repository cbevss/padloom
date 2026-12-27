#[path = "src/icon.rs"]
mod icon;
#[path = "src/pack_up.rs"]
mod pack_up;

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=src/icon.rs");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/pack_up.rs");

    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    // The best packing takes a while, so only the app that people get has it.
    let level = if std::env::var("PROFILE").as_deref() == Ok("release") { 19 } else { 1 };
    pack_up::folders(&["keyboards", "mice"], &out.join("packed"), level);

    let ico_path = out.join("padloom.ico");

    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for size in [16u32, 20, 24, 32, 40, 48, 64, 128, 256] {
        let img = ico::IconImage::from_rgba_data(size, size, icon::render(size));
        dir.add_entry(ico::IconDirEntry::encode(&img).expect("encode icon entry"));
    }
    let mut f = std::fs::File::create(&ico_path).expect("create ico");
    dir.write(&mut f).expect("write ico");
    drop(f);

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(ico_path.to_str().expect("utf8 path"));
        res.set("ProductName", "Padloom");
        res.set("FileDescription", "Padloom - controller to keyboard and mouse mapper");
        res.set("CompanyName", "cbevs");
        res.compile().expect("compile windows resources");
    }
}
