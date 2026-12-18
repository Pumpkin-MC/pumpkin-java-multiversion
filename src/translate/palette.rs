//! Paletted containers (block states and biomes in chunk sections).

use pumpkin_protocol::{
    VarInt,
    ser::{NetworkReadExt, NetworkWriteExt},
};

use super::ceil_log2;

eras! {
    pub enum PaletteFormat {
        /// Long arrays are length-prefixed.
        V1_18 = V_1_18,
        /// No prefix; the client derives the length from the bits.
        V1_21_5 = V_1_21_5,
    }
}

/// What a container holds, and the client's global palette.
pub struct Container<F: Fn(u32) -> u32> {
    pub entries: usize,
    /// Above this the palette is the global registry.
    pub max_indirect_bits: u8,
    /// Client's global palette width.
    pub direct_bits: u8,
    /// 26.4 id to the client's.
    pub remap: F,
}

const fn long_count(entries: usize, bits: u8) -> usize {
    if bits == 0 {
        return 0;
    }
    let per_long = 64 / bits as usize;
    entries.div_ceil(per_long)
}

fn write_longs(out: &mut Vec<u8>, longs: &[i64], format: PaletteFormat) -> Option<()> {
    if format == PaletteFormat::V1_18 {
        out.write_var_int(&VarInt(longs.len() as i32)).ok()?;
    }
    for &long in longs {
        out.write_i64_be(long).ok()?;
    }
    Some(())
}

/// Rewrites one 26.4 container for the client's format. Returns the long count written.
pub fn translate<F: Fn(u32) -> u32>(
    read: &mut &[u8],
    out: &mut Vec<u8>,
    container: &Container<F>,
    format: PaletteFormat,
) -> Option<usize> {
    let bits = read_bits(read)?;
    if bits == 0 {
        let id = read.get_var_int().ok()?.0 as u32;
        out.write_u8(0).ok()?;
        out.write_var_int(&VarInt((container.remap)(id) as i32))
            .ok()?;
        write_longs(out, &[], format)?;
        return Some(0);
    }

    let palette = if bits <= container.max_indirect_bits {
        Some(read_palette(read)?)
    } else {
        None
    };
    let longs = (0..long_count(container.entries, bits))
        .map(|_| read.get_i64_be().ok())
        .collect::<Option<Vec<_>>>()?;

    if let Some(palette) = palette {
        // Indices into the palette stay as they are.
        out.write_u8(bits).ok()?;
        out.write_var_int(&VarInt(palette.len() as i32)).ok()?;
        for id in palette {
            out.write_var_int(&VarInt((container.remap)(id) as i32))
                .ok()?;
        }
        write_longs(out, &longs, format)?;
        return Some(longs.len());
    }

    let repacked = repack(
        &longs,
        container.entries,
        bits,
        container.direct_bits,
        |id| (container.remap)(id),
    );
    out.write_u8(container.direct_bits).ok()?;
    write_longs(out, &repacked, format)?;
    Some(repacked.len())
}

/// Unpacks one 26.4 container into `entries` remapped values.
pub fn unpack<F: Fn(u32) -> u32>(
    read: &mut &[u8],
    entries: usize,
    max_indirect_bits: u8,
    remap: F,
) -> Option<Vec<u32>> {
    let bits = read_bits(read)?;
    if bits == 0 {
        let id = remap(read.get_var_int().ok()?.0 as u32);
        return Some(vec![id; entries]);
    }
    let palette = if bits <= max_indirect_bits {
        Some(
            read_palette(read)?
                .into_iter()
                .map(&remap)
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };
    let longs = (0..long_count(entries, bits))
        .map(|_| read.get_i64_be().ok())
        .collect::<Option<Vec<_>>>()?;
    let per_long = 64 / bits as usize;
    let mask = (1u64 << bits) - 1;
    let mut out = Vec::with_capacity(entries);
    for index in 0..entries {
        let word = longs.get(index / per_long).copied().unwrap_or(0) as u64;
        let raw = ((word >> ((index % per_long) * bits as usize)) & mask) as u32;
        let mapped = match &palette {
            Some(pal) => pal.get(raw as usize).copied().unwrap_or(0),
            None => remap(raw),
        };
        out.push(mapped);
    }
    Some(out)
}

/// Reads a container, expanding it to one 26.4 id per entry (no remap, nothing written).
pub fn decode(read: &mut &[u8], entries: usize, max_indirect_bits: u8) -> Option<Vec<u32>> {
    let bits = read_bits(read)?;
    if bits == 0 {
        let id = read.get_var_int().ok()?.0 as u32;
        return Some(vec![id; entries]);
    }

    let palette = if bits <= max_indirect_bits {
        Some(read_palette(read)?)
    } else {
        None
    };
    let longs = (0..long_count(entries, bits))
        .map(|_| read.get_i64_be().ok())
        .collect::<Option<Vec<_>>>()?;

    let per_long = 64 / bits as usize;
    let mask = (1u64 << bits) - 1;
    let mut out = Vec::with_capacity(entries);
    for index in 0..entries {
        let word = longs[index / per_long] as u64;
        let value = (word >> ((index % per_long) * bits as usize)) & mask;
        out.push(match &palette {
            Some(palette) => *palette.get(value as usize).unwrap_or(&0),
            None => value as u32,
        });
    }
    Some(out)
}

/// Bits per entry. `None` for a width no container has: the data is not a container, and
/// unpacking it would divide by zero.
fn read_bits(read: &mut &[u8]) -> Option<u8> {
    read.get_u8().ok().filter(|bits| *bits <= 32)
}

/// Reads the biomes of a section, one per block since 26.4, as the one per 4x4x4 cell older
/// clients have.
pub fn read_biome_cells(read: &mut &[u8], remap: impl Fn(u32) -> u32) -> Option<Vec<u32>> {
    const CELLS: usize = 4;
    let biomes = unpack(read, 4096, 8, remap)?;
    let mut cells = Vec::with_capacity(CELLS.pow(3));
    for y in 0..CELLS {
        for z in 0..CELLS {
            for x in 0..CELLS {
                // Where the cell weighs most: clients blur cells around the block two further
                // (vanilla 26.3 `BiomeManager.getBiome`)
                let block = |cell: usize| cell * 4 + 2;
                cells.push(biomes[(block(y) << 8) | (block(z) << 4) | block(x)]);
            }
        }
    }
    Some(cells)
}

/// Writes one biome per 4x4x4 cell as the client's container. Returns the long count written.
pub fn write_biome_cells(
    out: &mut Vec<u8>,
    cells: &[u32],
    direct_bits: u8,
    format: PaletteFormat,
) -> Option<usize> {
    /// Above this the palette is the global registry.
    const MAX_INDIRECT_BITS: u8 = 3;
    let mut palette = cells.to_vec();
    palette.sort_unstable();
    palette.dedup();

    let bits = ceil_log2(palette.len() as u32);
    let longs = if bits == 0 {
        out.write_u8(0).ok()?;
        out.write_var_int(&VarInt(palette[0] as i32)).ok()?;
        Vec::new()
    } else if bits <= MAX_INDIRECT_BITS {
        out.write_u8(bits).ok()?;
        out.write_var_int(&VarInt(palette.len() as i32)).ok()?;
        for id in &palette {
            out.write_var_int(&VarInt(*id as i32)).ok()?;
        }
        let indices: Vec<u32> = cells
            .iter()
            .map(|id| palette.partition_point(|other| other < id) as u32)
            .collect();
        pack(&indices, bits)
    } else {
        out.write_u8(direct_bits).ok()?;
        pack(cells, direct_bits)
    };
    write_longs(out, &longs, format)?;
    Some(longs.len())
}

/// Packs values without spanning longs.
fn pack(values: &[u32], bits: u8) -> Vec<i64> {
    let per_long = 64 / bits as usize;
    let mut out = vec![0i64; values.len().div_ceil(per_long)];
    for (i, &v) in values.iter().enumerate() {
        out[i / per_long] |= (u64::from(v) << ((i % per_long) * bits as usize)) as i64;
    }
    out
}

fn read_palette(read: &mut &[u8]) -> Option<Vec<u32>> {
    let len = read.get_var_int().ok()?.0;
    let mut palette = Vec::with_capacity(len.max(0) as usize);
    for _ in 0..len {
        palette.push(read.get_var_int().ok()?.0 as u32);
    }
    Some(palette)
}

/// Unpacks `entries` values of `from_bits`, maps them and packs them with `to_bits`.
pub(crate) fn repack(
    longs: &[i64],
    entries: usize,
    from_bits: u8,
    to_bits: u8,
    map: impl Fn(u32) -> u32,
) -> Vec<i64> {
    let from_per_long = 64 / from_bits as usize;
    let to_per_long = 64 / to_bits as usize;
    let from_mask = (1u64 << from_bits) - 1;
    let to_mask = (1u64 << to_bits) - 1;
    let mut out = vec![0i64; long_count(entries, to_bits)];
    for index in 0..entries {
        let word = longs.get(index / from_per_long).copied().unwrap_or(0) as u64;
        let value = (word >> ((index % from_per_long) * from_bits as usize)) & from_mask;
        let mapped = u64::from(map(value as u32)) & to_mask;
        out[index / to_per_long] |= (mapped << ((index % to_per_long) * to_bits as usize)) as i64;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repack_widens_and_maps() {
        let values: Vec<u32> = (0..64).collect();
        let packed = repack(&pack(&values, 6), 64, 6, 7, |v| v + 1);
        let expected = pack(&values.iter().map(|v| v + 1).collect::<Vec<_>>(), 7);
        assert_eq!(packed, expected);
    }

    /// One 26.4 container with a palette, 4 bits per entry.
    fn per_block(palette: &[u32], index: impl Fn(usize, usize, usize) -> u32) -> Vec<u8> {
        let mut out = vec![4];
        out.write_var_int(&VarInt(palette.len() as i32)).unwrap();
        for id in palette {
            out.write_var_int(&VarInt(*id as i32)).unwrap();
        }
        let indices: Vec<u32> = (0..4096)
            .map(|i| index(i & 15, i >> 8, (i >> 4) & 15))
            .collect();
        write_longs(&mut out, &pack(&indices, 4), PaletteFormat::V1_21_5).unwrap();
        out
    }

    #[test]
    fn biomes_are_read_per_block_and_written_per_cell() {
        // Biome 10 or 11 by cell, along each axis
        let data = per_block(&[10, 11], |x, y, z| u32::from(x >= 4 && y >= 8 && z >= 12));
        let mut read = data.as_slice();
        let cells = read_biome_cells(&mut read, |id| id + 1).unwrap();
        assert!(read.is_empty(), "the whole container is read");
        assert_eq!(cells.len(), 64);
        for (i, cell) in cells.iter().enumerate() {
            let (x, y, z) = (i & 3, i >> 4, (i >> 2) & 3);
            let other = x >= 1 && y >= 2 && z >= 3;
            assert_eq!(*cell, if other { 12 } else { 11 }, "cell {x} {y} {z}");
        }

        let mut out = Vec::new();
        let longs = write_biome_cells(&mut out, &cells, 7, PaletteFormat::V1_21_5).unwrap();
        assert_eq!((longs, out.len()), (1, 4 + 8));
        assert_eq!(out[..4], [1, 2, 11, 12]);
        assert_eq!(unpack(&mut out.as_slice(), 64, 3, |id| id), Some(cells));
    }

    #[test]
    fn many_biomes_use_the_clients_global_palette() {
        let cells: Vec<u32> = (0..64).map(|i| i % 9).collect();
        let mut out = Vec::new();
        write_biome_cells(&mut out, &cells, 7, PaletteFormat::V1_21_5).unwrap();
        assert_eq!(out[0], 7);
        assert_eq!(unpack(&mut out.as_slice(), 64, 3, |id| id), Some(cells));
    }

    #[test]
    fn a_width_no_container_has_is_no_container() {
        assert_eq!(unpack(&mut [200; 64].as_slice(), 4096, 8, |id| id), None);
    }
}
