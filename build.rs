fn main() {
    println!("cargo:rerun-if-changed=assets/icon.png");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows_icon();
    }
}

#[cfg(windows)]
fn windows_icon() {
    use std::{env, fs, path::PathBuf};

    use image::{
        ExtendedColorType,
        codecs::ico::{IcoEncoder, IcoFrame},
        imageops::FilterType,
    };

    let source = image::open("assets/icon.png").expect("read assets/icon.png");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let icon = out.join("translator.ico");
    let frames: Vec<_> = [16, 24, 32, 48, 64, 128, 256]
        .into_iter()
        .map(|side| {
            let rgba = source.resize(side, side, FilterType::Lanczos3).into_rgba8();
            IcoFrame::as_png(
                rgba.as_raw(),
                rgba.width(),
                rgba.height(),
                ExtendedColorType::Rgba8,
            )
            .expect("encode icon frame")
        })
        .collect();
    IcoEncoder::new(fs::File::create(&icon).expect("create Windows icon"))
        .encode_images(&frames)
        .expect("encode Windows icon");
    let resource = out.join("translator.rc");
    let icon = icon.to_string_lossy().replace('\\', "/");
    let source = format!("#pragma code_page(65001)\n1 ICON \"{icon}\"\n");
    fs::write(&resource, source).expect("write Windows resource");
    embed_resource::compile_for(&resource, ["ai-translator"], embed_resource::NONE)
        .manifest_required()
        .expect("compile and embed Windows app icon");
}
