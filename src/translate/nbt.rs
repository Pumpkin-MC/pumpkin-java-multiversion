//! Network NBT: copied as bytes, with a named root before 1.20.2.

use std::io::{Read, Write};

use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use pumpkin_nbt::{Nbt, compound::NbtCompound, tag::NbtTag};
use pumpkin_protocol::ser::NetworkReadExt;
use pumpkin_util::version::JavaMinecraftVersion;

eras! {
    pub enum NbtRoot {
        /// Gzipped with an i16 length prefix (client items).
        Gzipped = V_1_7_2,
        /// The root compound has an (empty) name.
        Named = V_1_8,
        /// Nameless root.
        Nameless = V_1_20_2,
    }
}

fn be_len(data: &[u8], at: usize, width: usize) -> Option<usize> {
    let bytes = data.get(at..at + width)?;
    let value = bytes.iter().fold(0i64, |acc, &b| (acc << 8) | i64::from(b));
    // i32 lengths are signed
    let value = if width == 4 {
        i64::from(value as u32 as i32)
    } else {
        value
    };
    usize::try_from(value).ok()
}

/// Byte length of one `tag_type` payload at the start of `data`.
fn payload_len(data: &[u8], tag_type: u8) -> Option<usize> {
    Some(match tag_type {
        0 => 0,
        1 => 1,
        2 => 2,
        3 | 5 => 4,
        4 | 6 => 8,
        7 => 4 + be_len(data, 0, 4)?,
        8 => 2 + be_len(data, 0, 2)?,
        9 => {
            let element = *data.first()?;
            let count = be_len(data, 1, 4)?;
            let mut at = 5;
            for _ in 0..count {
                at += payload_len(data.get(at..)?, element)?;
            }
            at
        }
        10 => {
            let mut at = 0;
            loop {
                let child = *data.get(at)?;
                at += 1;
                if child == 0 {
                    break at;
                }
                at += 2 + be_len(data, at, 2)?;
                at += payload_len(data.get(at..)?, child)?;
            }
        }
        11 => 4 + 4 * be_len(data, 0, 4)?,
        12 => 4 + 8 * be_len(data, 0, 4)?,
        _ => return None,
    })
}

/// Reads the NBT of a client's item before 1.20.5: a named root before 1.20.2, gzip with an i16
/// length in 1.7. The inner `None` is an item without (readable) NBT.
pub fn read_item_nbt(
    data: &mut &[u8],
    version: JavaMinecraftVersion,
) -> Option<Option<NbtCompound>> {
    /// Vanilla's limit for NBT from the network.
    const MAX_UNZIPPED: u64 = 2 * 1024 * 1024;

    let root = NbtRoot::of(version);
    if root != NbtRoot::Gzipped {
        return read_root(data, root == NbtRoot::Named);
    }
    let len = i16::from_be_bytes(data.get(..2)?.try_into().ok()?);
    let (zipped, rest) = data
        .get(2..)?
        .split_at_checked(usize::try_from(len).unwrap_or(0))?;
    *data = rest;
    let mut unzipped = Vec::new();
    let read = GzDecoder::new(zipped)
        .take(MAX_UNZIPPED)
        .read_to_end(&mut unzipped);
    Some(
        read.ok()
            .and_then(|_| read_root(&mut unzipped.as_slice(), true))
            .flatten(),
    )
}

fn read_root(data: &mut &[u8], named: bool) -> Option<Option<NbtCompound>> {
    let tag_type = *data.first()?;
    let mut at = 1;
    if tag_type != 0 && named {
        at += 2 + be_len(data, 1, 2)?;
    }
    let len = payload_len(data.get(at..)?, tag_type)?;
    let payload = data.get(at..at + len)?;
    *data = &data[at + len..];
    if tag_type == 0 {
        return Some(None);
    }
    let nameless = [&[tag_type], payload].concat();
    let nbt = nameless
        .as_slice()
        .get_nbt_with_version(&pumpkin_data::packet::CURRENT_MC_VERSION);
    Some(match nbt {
        Ok(Some(NbtTag::Compound(nbt))) => Some(nbt),
        _ => None,
    })
}

/// Writes the NBT of an item before 1.20.5.
pub fn write_item_nbt(
    nbt: Option<NbtCompound>,
    version: JavaMinecraftVersion,
    out: &mut Vec<u8>,
) -> std::io::Result<()> {
    let gzipped = NbtRoot::of(version) == NbtRoot::Gzipped;
    let Some(nbt) = nbt else {
        // A length of -1, or TAG_End
        out.extend_from_slice(if gzipped { &[0xFF, 0xFF] } else { &[0] });
        return Ok(());
    };
    let nbt = Nbt::from(nbt).write_unnamed();
    if !gzipped {
        write_network_nbt(&nbt, version, out);
        return Ok(());
    }
    let mut named = Vec::new();
    write_network_nbt(&nbt, version, &mut named);
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&named)?;
    let compressed = encoder.finish()?;
    let len = i16::try_from(compressed.len()).map_err(std::io::Error::other)?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&compressed);
    Ok(())
}

/// Splits one 26.4 network NBT (type byte + nameless root) off `data`.
pub fn split_network_nbt<'a>(data: &mut &'a [u8]) -> Option<&'a [u8]> {
    let tag_type = *data.first()?;
    let len = 1 + payload_len(data.get(1..)?, tag_type)?;
    let (nbt, rest) = data.split_at_checked(len)?;
    *data = rest;
    Some(nbt)
}

/// Writes a 26.4 network NBT for `version`.
pub fn write_network_nbt(nbt: &[u8], version: JavaMinecraftVersion, out: &mut Vec<u8>) {
    let Some((&tag_type, payload)) = nbt.split_first() else {
        return;
    };
    out.push(tag_type);
    if tag_type != 0 && NbtRoot::of(version) != NbtRoot::Nameless {
        out.extend_from_slice(&[0, 0]);
    }
    out.extend_from_slice(payload);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_matches_written_length() {
        let mut inner = NbtCompound::new();
        inner.put("list", NbtTag::List(vec![NbtTag::Int(1), NbtTag::Int(2)]));
        inner.put("longs", NbtTag::LongArray(vec![1, 2, 3]));
        let mut root = NbtCompound::new();
        root.put("name", NbtTag::String("chest".into()));
        root.put("inner", NbtTag::Compound(inner));
        let bytes = Nbt::from(root).write_unnamed();

        let mut data = [bytes.as_ref(), &[0xAB]].concat();
        let mut slice = data.as_mut_slice() as &[u8];
        let nbt = split_network_nbt(&mut slice).unwrap();
        assert_eq!(nbt, bytes.as_ref());
        assert_eq!(slice, &[0xAB]);
    }
}
