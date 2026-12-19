//! Replacements for the blocks and items added from 1.8 to 1.12, for the versions before.
//!
//! Via has no tables below 1.12, where block states are `id << 4 | metadata` and items
//! `id << 4 | damage`.

const STONE_SLAB: u32 = 44;
const QUARTZ: u32 = 155;
const STAINED_CLAY: u32 = 159;

/// `packed` from the next newer version as `version` knows it. Only the steps of [`super::via`]
/// that added something.
pub fn downgrade(packed: u32, version: &str, is_item: bool) -> u32 {
    let (id, data) = (packed >> 4, packed & 0xF);
    let (id, data) = match version {
        "V_1_11" => to_1_11(id, data),
        "V_1_10" => to_1_10(id, data),
        "V_1_9" => to_1_9(id, data),
        "V_1_8" => to_1_8(id, data, is_item),
        "V_1_7_6" => to_1_7(id, data),
        _ => (id, data),
    };
    id << 4 | data
}

const fn to_1_11(id: u32, data: u32) -> (u32, u32) {
    match id {
        // Glazed terracotta, one block per color
        235..=250 => (STAINED_CLAY, id - 235),
        // Concrete and concrete powder
        251 => (STAINED_CLAY, data),
        252 => (35, data),
        // Knowledge book
        453 => (340, 0),
        _ => (id, data),
    }
}

const fn to_1_10(id: u32, data: u32) -> (u32, u32) {
    match id {
        // Observer as a dispenser, with the same metadata
        218 => (23, data),
        // Shulker boxes, one block per color
        219..=234 => (STAINED_CLAY, id - 219),
        // Totem of undying, shulker shell, iron nugget
        449 => (266, 0),
        450 => (351, 5),
        452 => (371, 0),
        _ => (id, data),
    }
}

const fn to_1_9(id: u32, data: u32) -> (u32, u32) {
    match id {
        // Magma, nether wart block, red nether bricks
        213 => (87, 0),
        214 => (35, 14),
        215 => (112, 0),
        // Bone block as a quartz pillar
        216 => (QUARTZ, pillar(data)),
        // Structure void
        217 => (0, 0),
        _ => (id, data),
    }
}

const fn to_1_8(id: u32, data: u32, is_item: bool) -> (u32, u32) {
    match id {
        // End rod as a torch pointing the same way
        198 if is_item => (50, 0),
        198 => (
            50,
            match data {
                2 => 4,
                3 => 3,
                4 => 2,
                5 => 1,
                _ => 5,
            },
        ),
        // Chorus plant and flower
        199 => (35, 10),
        200 => (35, 2),
        // Purpur
        201 => (QUARTZ, 0),
        202 => (QUARTZ, pillar(data)),
        203 => (156, data),
        204 => (43, 7),
        205 => (STONE_SLAB, 7 | data & 8),
        // End stone bricks
        206 => (121, 0),
        // Beetroots as carrots, which have 8 ages instead of 4
        207 => (141, if data >= 3 { 7 } else { data * 2 }),
        // Grass path as coarse dirt
        208 => (3, 1),
        // End gateway as an end portal
        209 => (119, 0),
        // Repeating and chain command blocks, structure block
        210 | 211 | 255 => (137, 0),
        // Frosted ice
        212 => (79, 0),
        // End crystal
        426 => (399, 0),
        // Chorus fruit and popped chorus fruit
        432 => (260, 0),
        433 => (406, 0),
        // Beetroot, its seeds and soup
        434 => (391, 0),
        435 => (295, 0),
        436 => (282, 0),
        // Dragon breath
        437 => (374, 0),
        // Splash and lingering potions
        438 | 441 => (373, 0),
        // Spectral and tipped arrows
        439 | 440 => (262, 0),
        // Shield, elytra
        442 => (265, 0),
        443 => (303, 0),
        // Boats of other woods
        444..=448 => (333, 0),
        _ => (id, data),
    }
}

const fn to_1_7(id: u32, data: u32) -> (u32, u32) {
    match id {
        // Granite, diorite and andesite
        1 => (1, 0),
        // Slime block and barrier
        165 => (95, 5),
        166 => (20, 0),
        // Iron trapdoor
        167 => (96, data),
        // Prismarine, sea lantern
        168 => (STAINED_CLAY, 9),
        169 => (89, 0),
        // Banners as signs
        176 => (63, data),
        177 => (68, data),
        425 => (323, 0),
        // Inverted daylight detector
        178 => (151, data),
        // Red sandstone
        179 => (24, data),
        180 => (128, data),
        181 => (43, 1 | data & 8),
        182 => (STONE_SLAB, 1 | data & 8),
        // Fence gates, fences and doors of other woods
        183..=187 => (107, data),
        188..=192 => (85, 0),
        193..=197 => (64, data),
        427..=431 => (324, 0),
        // Prismarine shard and crystals
        409 => (406, 0),
        410 => (348, 0),
        // Rabbit, its stew, foot and hide
        411 => (365, 0),
        412 => (366, 0),
        413 => (282, 0),
        414 => (352, 0),
        415 => (334, 0),
        // Armor stand
        416 => (280, 0),
        // Mutton
        423 => (363, 0),
        424 => (364, 0),
        _ => (id, data),
    }
}

/// Metadata of a pillar by axis as that of a quartz pillar.
const fn pillar(data: u32) -> u32 {
    match data >> 2 {
        1 => 3,
        2 => 4,
        _ => 2,
    }
}
