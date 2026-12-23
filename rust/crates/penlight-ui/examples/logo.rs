//! Writes the logo files into `assets/`: `cargo run -p penlight-ui --example logo`

fn main() -> std::io::Result<()> {
    use penlight_ui::logo;
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let write = |name: &str, svg: String| std::fs::write(folder.join(name), svg);
    write("logo-on-dark.svg", logo::word_svg("#F3F5F2", "#FFCF2E"))?;
    write("logo-on-light.svg", logo::word_svg("#171C1F", "#E9AE00"))?;
    write("icon.svg", logo::icon_svg(116.0))?;
    write("icon-square.svg", logo::icon_svg(0.0))?;
    println!("wrote 4 files to {}", folder.display());
    Ok(())
}
