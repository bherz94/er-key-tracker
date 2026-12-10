//! The game's `DataN.bhd` / `DataN.bdt` pairs (BHD5).
//!
//! Each `.bhd` header is RSA-"encrypted" with a private key, so it is read with the
//! public key. The randomizer ships those public keys inside its exe, so they are read
//! from there rather than kept in this source. File contents in the `.bdt` may have
//! AES-128-ECB encrypted ranges, with the key stored in the header.

use aes::cipher::{generic_array::GenericArray, BlockDecrypt, KeyInit};
use aes::Aes128;
use anyhow::{bail, Context, Result};
use base64::Engine;
use num_bigint::BigUint;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub struct RsaKey {
    n: BigUint,
    e: BigUint,
    size: usize,
}

/// Public keys embedded in the randomizer exe as UTF-16 PEM strings.
pub fn keys_from_exe(exe: &Path) -> Result<Vec<RsaKey>> {
    let bytes = std::fs::read(exe).with_context(|| format!("reading {}", exe.display()))?;
    let wide: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let mut keys = Vec::new();
    // The strings may start at an odd byte offset, so try both alignments.
    for text in [String::from_utf16_lossy(&wide), {
        let w: Vec<u16> = bytes[1..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&w)
    }] {
        const BEGIN: &str = "-----BEGIN RSA PUBLIC KEY-----";
        const END: &str = "-----END RSA PUBLIC KEY-----";
        let mut rest = text.as_str();
        while let Some(start) = rest.find(BEGIN) {
            let body = &rest[start + BEGIN.len()..];
            let Some(end) = body.find(END) else { break };
            let b64: String = body[..end].chars().filter(|c| !c.is_whitespace()).collect();
            if let Ok(der) = base64::engine::general_purpose::STANDARD.decode(b64) {
                if let Some(k) = parse_rsa_public_key(&der) {
                    keys.push(k);
                }
            }
            rest = &body[end..];
        }
    }
    if keys.is_empty() {
        bail!("no archive keys found in {}", exe.display());
    }
    Ok(keys)
}

/// DER `RSAPublicKey ::= SEQUENCE { modulus INTEGER, publicExponent INTEGER }`.
fn parse_rsa_public_key(der: &[u8]) -> Option<RsaKey> {
    fn tlv(d: &[u8]) -> Option<(u8, &[u8], &[u8])> {
        let tag = *d.first()?;
        let first = *d.get(1)? as usize;
        let (len, hdr) = if first < 0x80 {
            (first, 2)
        } else {
            let n = first & 0x7f;
            let mut len = 0usize;
            for i in 0..n {
                len = (len << 8) | *d.get(2 + i)? as usize;
            }
            (len, 2 + n)
        };
        let body = d.get(hdr..hdr + len)?;
        Some((tag, body, &d[hdr + len..]))
    }
    let (tag, seq, _) = tlv(der)?;
    if tag != 0x30 {
        return None;
    }
    let (t1, n, rest) = tlv(seq)?;
    let (t2, e, _) = tlv(rest)?;
    if t1 != 2 || t2 != 2 {
        return None;
    }
    let n = BigUint::from_bytes_be(n);
    let size = ((n.bits() + 7) / 8) as usize;
    Some(RsaKey { n, e: BigUint::from_bytes_be(e), size })
}

impl RsaKey {
    fn decrypt_block(&self, block: &[u8]) -> Vec<u8> {
        let m = BigUint::from_bytes_be(block).modpow(&self.e, &self.n).to_bytes_be();
        let out_len = self.size - 1;
        if m.len() >= out_len {
            m[m.len() - out_len..].to_vec()
        } else {
            let mut v = vec![0u8; out_len - m.len()];
            v.extend_from_slice(&m);
            v
        }
    }

    /// Block by block, spread over all cores: a 7 MB header is ~28k modpow calls.
    fn decrypt(&self, data: &[u8]) -> Vec<u8> {
        let blocks: Vec<&[u8]> = data.chunks(self.size).collect();
        // Half the cores: this also runs inside the game, which shouldn't stutter.
        let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).max(1));
        let per = blocks.len().div_ceil(threads).max(1);
        std::thread::scope(|s| {
            let parts: Vec<_> = blocks
                .chunks(per)
                .map(|part| s.spawn(move || part.iter().flat_map(|b| self.decrypt_block(b)).collect::<Vec<u8>>()))
                .collect();
            parts.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
        })
    }
}

/// Elden Ring's 64-bit path hash.
pub fn path_hash(path: &str) -> u64 {
    let mut p = path.to_lowercase().replace('\\', "/");
    if !p.starts_with('/') {
        p.insert(0, '/');
    }
    p.bytes().fold(0u64, |h, b| h.wrapping_mul(0x85).wrapping_add(b as u64))
}

#[derive(Clone)]
struct Entry {
    bdt: usize,
    offset: u64,
    padded: u64,
    unpadded: u64,
    aes: Option<([u8; 16], Vec<(i64, i64)>)>,
}

pub struct Archives {
    bdts: Vec<PathBuf>,
    entries: HashMap<u64, Entry>,
}

fn rd_u32(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("bhd truncated")?.try_into()?))
}
fn rd_u64(d: &[u8], o: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(d.get(o..o + 8).context("bhd truncated")?.try_into()?))
}

impl Archives {
    /// Opens every `*.bhd` in the game folder that one of `keys` decrypts.
    /// Later archives (DLC) override earlier ones for the same path.
    pub fn open(game_dir: &Path, keys: &[RsaKey]) -> Result<Archives> {
        let mut names: Vec<PathBuf> = std::fs::read_dir(game_dir)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().map_or(false, |x| x.eq_ignore_ascii_case("bhd")))
            .collect();
        // Data0..3 first, then DLC, so DLC entries win.
        names.sort_by_key(|p| {
            let n = p.file_name().unwrap().to_string_lossy().to_lowercase();
            (n.starts_with("dlc"), n)
        });

        let mut out = Archives { bdts: Vec::new(), entries: HashMap::new() };
        for bhd in names {
            let raw = std::fs::read(&bhd)?;
            let Some(plain) = keys.iter().find_map(|k| {
                let first = k.decrypt_block(&raw[..k.size.min(raw.len())]);
                first.starts_with(b"BHD5").then(|| k.decrypt(&raw))
            }) else {
                continue;
            };
            let bdt_idx = out.bdts.len();
            out.bdts.push(bhd.with_extension("bdt"));
            out.parse(&plain, bdt_idx).with_context(|| format!("parsing {}", bhd.display()))?;
        }
        if out.bdts.is_empty() {
            bail!("no readable game archives in {}", game_dir.display());
        }
        Ok(out)
    }

    fn parse(&mut self, d: &[u8], bdt: usize) -> Result<()> {
        let buckets = rd_u32(d, 0x10)? as usize;
        let buckets_off = rd_u32(d, 0x14)? as usize;
        for b in 0..buckets {
            let count = rd_u32(d, buckets_off + b * 8)? as usize;
            let off = rd_u32(d, buckets_off + b * 8 + 4)? as usize;
            for i in 0..count {
                let h = off + i * 40;
                let hash = rd_u64(d, h)?;
                let padded = rd_u32(d, h + 8)? as u64;
                let unpadded = rd_u32(d, h + 12)? as u64;
                let offset = rd_u64(d, h + 16)?;
                let aes_off = rd_u64(d, h + 32)? as usize;
                let aes = if aes_off != 0 {
                    let key: [u8; 16] = d.get(aes_off..aes_off + 16).context("aes key")?.try_into()?;
                    let n = rd_u32(d, aes_off + 16)? as usize;
                    let mut ranges = Vec::with_capacity(n);
                    for r in 0..n {
                        let s = rd_u64(d, aes_off + 20 + r * 16)? as i64;
                        let e = rd_u64(d, aes_off + 28 + r * 16)? as i64;
                        ranges.push((s, e));
                    }
                    Some((key, ranges))
                } else {
                    None
                };
                self.entries.insert(hash, Entry { bdt, offset, padded, unpadded, aes });
            }
        }
        Ok(())
    }

    pub fn contains(&self, path: &str) -> bool {
        self.entries.contains_key(&path_hash(path))
    }

    /// Size of a file inside the archives.
    pub fn len(&self, path: &str) -> Option<u64> {
        self.entries.get(&path_hash(path)).map(|e| if e.unpadded != 0 { e.unpadded } else { e.padded })
    }

    /// Reads `len` bytes at `start` of a file inside the archives, decrypting as needed.
    pub fn read_range(&self, path: &str, start: u64, len: u64) -> Result<Vec<u8>> {
        let e = self.entries.get(&path_hash(path)).with_context(|| format!("{path} not in the game archives"))?;
        // AES works on 16-byte blocks, so read whole blocks around the range.
        let a = start & !15;
        let b = ((start + len + 15) & !15).min(e.padded.max(start + len));
        let mut f = File::open(&self.bdts[e.bdt])?;
        f.seek(SeekFrom::Start(e.offset + a))?;
        let mut buf = vec![0u8; (b - a) as usize];
        f.read_exact(&mut buf)?;
        if let Some((key, ranges)) = &e.aes {
            let cipher = Aes128::new(GenericArray::from_slice(key));
            for &(rs, re) in ranges {
                if rs < 0 || re <= rs {
                    continue;
                }
                let (rs, re) = (rs as u64, re as u64);
                let lo = rs.max(a);
                let hi = re.min(b);
                // Ranges are block aligned relative to the file start.
                let mut p = lo;
                while p + 16 <= hi {
                    if (p - rs) % 16 == 0 {
                        let i = (p - a) as usize;
                        cipher.decrypt_block(GenericArray::from_mut_slice(&mut buf[i..i + 16]));
                        p += 16;
                    } else {
                        p += 16 - (p - rs) % 16;
                    }
                }
            }
        }
        let s = (start - a) as usize;
        Ok(buf[s..s + len as usize].to_vec())
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        let len = self.len(path).with_context(|| format!("{path} not in the game archives"))?;
        self.read_range(path, 0, len)
    }
}
