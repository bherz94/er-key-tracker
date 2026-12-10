//! `explore <game dir> <randomizer exe> <out dir> <icon id>...`: extracts icons as PNGs.
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let t = std::time::Instant::now();
    let ids: Vec<u16> = args[4..].iter().map(|s| s.parse().unwrap()).collect();
    let icons = er_archive::extract_icons(Path::new(&args[1]), Path::new(&args[2]), &ids, 96)?;
    println!("{} of {} icons in {:?}", icons.len(), ids.len(), t.elapsed());
    for (id, img) in &icons {
        er_archive::write_png(img, &Path::new(&args[3]).join(format!("icon_{id}.png")))?;
        er_archive::write_png(&er_archive::greyed(img), &Path::new(&args[3]).join(format!("icon_{id}_grey.png")))?;
    }
    Ok(())
}
