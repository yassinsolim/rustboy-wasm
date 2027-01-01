//! Writes the assembled cartridges to `roms/`:
//! `cargo run -p rustboy-roms --example export`

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../roms");
    std::fs::create_dir_all(dir)?;
    for game in rustboy_roms::HOMEBREW {
        let path = format!("{dir}/{}", game.file_name());
        std::fs::write(&path, game.build()?)?;
        println!("{path}");
    }
    Ok(())
}
