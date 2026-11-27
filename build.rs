#[path = "src/icon.rs"]
mod icon;

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=src/icon.rs");
    println!("cargo:rerun-if-changed=build.rs");

    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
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
