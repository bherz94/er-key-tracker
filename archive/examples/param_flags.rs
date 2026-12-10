//! `param_flags <game dir> <regulation.bin> shop|lot|enemylot <row id>...`
//! Prints the event flags a randomized regulation.bin uses for shop lineup rows
//! (`eventFlag_forStock`) or ItemLotParam_map / ItemLotParam_enemy rows (`getItemFlagId`). Offline check
//! of what the overlay sees in game.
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
    let enc = std::fs::read(&args[2])?;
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
    formats::init_oodle(game);
    let bnd = formats::decompress_dcx(&plain)?;
    let entries = formats::bnd4_entries(&bnd)?;
    let param = match args[3].as_str() {
        "shop" => "ShopLineupParam.param",
        "enemylot" => "ItemLotParam_enemy.param",
        _ => "ItemLotParam_map.param",
    };
    let e = entries.iter().find(|e| formats::base_name(&e.name) == param).expect("param");
    let p = &bnd[e.offset as usize..(e.offset + e.size) as usize];
    let rows = u16::from_le_bytes([p[0x0A], p[0x0B]]) as usize;
    for g in &args[4..] {
        let want: i32 = g.parse()?;
        for r in 0..rows {
            let o = 0x40 + r * 24;
            if i32::from_le_bytes(p[o..o + 4].try_into()?) != want {
                continue;
            }
            let data = u64::from_le_bytes(p[o + 8..o + 16].try_into()?) as usize;
            if args[3] == "shop" {
                let row = unsafe { &*(p[data..].as_ptr() as *const eldenring::param::SHOP_LINEUP_PARAM) };
                println!("shop {want}: equip {} type {} stock {} flag {}", row.equip_id(), row.equip_type(), row.sell_quantity(), row.event_flag_for_stock());
            } else {
                let row = unsafe { &*(p[data..].as_ptr() as *const eldenring::param::ITEMLOT_PARAM_ST) };
                println!("lot {want}: item {} category {} flag {}", row.lot_item_id01(), row.lot_item_category01(), row.get_item_flag_id());
            }
        }
    }
    Ok(())
}
