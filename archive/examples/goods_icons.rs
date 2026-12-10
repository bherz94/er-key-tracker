//! `goods_icons <game dir> <randomizer exe> <out dir> <goods id>...`
//! Reads EquipParamGoods from the game's regulation.bin to find each goods row's
//! icon ID, then extracts those icons. Offline check of what the overlay does in game.
use aes::cipher::{generic_array::GenericArray, BlockDecrypt, KeyInit};
use er_archive::formats;
use std::path::Path;

/// The regulation.bin AES key is not shipped in this repo: set ER_REGULATION_KEY to its
/// 64 hex digits (it is published with the usual param editing tools).
fn regulation_key() -> anyhow::Result<[u8; 32]> {
    let hex = std::env::var("ER_REGULATION_KEY").map_err(|_| anyhow::anyhow!("set ER_REGULATION_KEY to the regulation.bin AES key (64 hex digits)"))?;
    let hex: String = hex.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    anyhow::ensure!(hex.len() == 64, "ER_REGULATION_KEY must be 64 hex digits");
    let mut key = [0u8; 32];
    for (i, b) in key.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)?;
    }
    Ok(key)
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let game = Path::new(&args[1]);
    let enc = std::fs::read(game.join("regulation.bin"))?;
    let cipher = aes::Aes256::new(GenericArray::from_slice(&regulation_key()?));
    let mut prev: [u8; 16] = enc[..16].try_into()?;
    let mut plain = Vec::with_capacity(enc.len());
    for block in enc[16..].chunks_exact(16) {
        let mut b = GenericArray::clone_from_slice(block);
        cipher.decrypt_block(&mut b);
        for i in 0..16 {
            b[i] ^= prev[i];
        }
        prev = block.try_into()?;
        plain.extend_from_slice(&b);
    }
    println!("decrypted head {:?}", String::from_utf8_lossy(&plain[..4]));
    formats::init_oodle(game);
    let bnd = formats::decompress_dcx(&plain)?;
    let entries = formats::bnd4_entries(&bnd)?;
    let e = entries.iter().find(|e| formats::base_name(&e.name) == "EquipParamGoods.param").expect("goods param");
    let p = &bnd[e.offset as usize..(e.offset + e.size) as usize];
    let rows = u16::from_le_bytes([p[0x0A], p[0x0B]]) as usize;
    let mut ids = Vec::new();
    for g in &args[4..] {
        let want: i32 = g.parse()?;
        let mut found = None;
        for r in 0..rows {
            let o = 0x40 + r * 24;
            let id = i32::from_le_bytes(p[o..o + 4].try_into()?);
            if id == want {
                let data = u64::from_le_bytes(p[o + 8..o + 16].try_into()?) as usize;
                let row = unsafe { &*(p[data..].as_ptr() as *const eldenring::param::EQUIP_PARAM_GOODS_ST) };
                found = Some(row.icon_id());
            }
        }
        println!("goods {want}: icon {found:?}");
        if let Some(i) = found {
            ids.push((want, i));
        }
    }
    let icons = er_archive::extract_icons(game, Path::new(&args[2]), &ids.iter().map(|x| x.1).collect::<Vec<_>>(), 96)?;
    for (goods, icon) in ids {
        if let Some(img) = icons.get(&icon) {
            er_archive::write_png(img, &Path::new(&args[3]).join(format!("goods_{goods}.png")))?;
        } else {
            println!("no texture for icon {icon}");
        }
    }
    Ok(())
}
