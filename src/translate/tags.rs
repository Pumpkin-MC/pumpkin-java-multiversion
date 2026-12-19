//! UPDATE_TAGS.

use std::{cell::OnceCell, collections::HashMap};

use pumpkin_data::{Block, BlockId, entity::EntityType, item::Item};
use pumpkin_protocol::{
    ClientPacket, VarInt,
    java::client::play::CUpdateTagsPlay,
    ser::{NetworkReadExt, NetworkReadSliceExt, NetworkWriteExt},
};
use pumpkin_util::version::JavaMinecraftVersion;

use crate::remap::{
    entity_id_remap::remap_entity_id_for_version, item_id_remap::remap_item_id_for_version,
};
use crate::tag::RegistryKey;
use crate::translate::{
    block::remap_state,
    registry::{current_names, id_remap_or_drop, missing_tags},
};

include!(concat!(env!("OUT_DIR"), "/block_id.rs"));

/// 26.4 block ids as the client's. Blocks the client lacks become the block their default
/// state is shown as, like Via's block state substitutes.
struct BlockIds {
    version: JavaMinecraftVersion,
    /// Via's block id table for the client; `None` when the ids are unchanged.
    table: Option<&'static [i32]>,
    /// Client state to client block, from the blocks both versions have. Built on first use.
    state_owner: OnceCell<HashMap<u32, u32>>,
}

impl BlockIds {
    /// `None` before 1.13, which has no block tags.
    fn new(version: JavaMinecraftVersion) -> Option<Self> {
        let (_, table) = BLOCK_IDS
            .iter()
            .rev()
            .find(|(start, _)| version >= *start)?;
        Some(Self {
            version,
            table: *table,
            state_owner: OnceCell::new(),
        })
    }

    fn mapped(&self, id: u16) -> Option<u32> {
        match self.table {
            None => Some(u32::from(id)),
            Some(table) => table
                .get(usize::from(id))
                .and_then(|&id| u32::try_from(id).ok()),
        }
    }

    fn get(&self, id: u32) -> Option<u32> {
        let id = u16::try_from(id).ok()?;
        if let Some(mapped) = self.mapped(id) {
            return Some(mapped);
        }
        let block = Block::from_id(BlockId::new(id)?);
        let state = remap_state(u32::from(block.default_state.id.as_u16()), self.version);
        self.state_owner
            .get_or_init(|| {
                let mut owner = HashMap::new();
                for id in 0..BlockId::COUNT {
                    let (Some(block_id), Some(client_block)) = (BlockId::new(id), self.mapped(id))
                    else {
                        continue;
                    };
                    for state in Block::from_id(block_id).states {
                        owner
                            .entry(remap_state(u32::from(state.id.as_u16()), self.version))
                            .or_insert(client_block);
                    }
                }
                owner
            })
            .get(&state)
            .copied()
    }
}

/// 26.4 block id as the client's: the numeric id before 1.13. Blocks Via has no id for become
/// air.
#[must_use]
pub fn block_id(id: u32, version: JavaMinecraftVersion) -> u32 {
    let Some(block_id) = u16::try_from(id).ok().and_then(BlockId::new) else {
        return 0;
    };
    match BlockIds::new(version) {
        Some(blocks) => blocks.mapped(block_id.as_u16()).unwrap_or(0),
        None => {
            let state = Block::from_id(block_id).default_state.id;
            remap_state(u32::from(state.as_u16()), version) >> 4
        }
    }
}

/// How a registry's 26.4 ids become the client's.
enum IdMap {
    Block(Option<BlockIds>),
    Item,
    EntityType,
    /// Synced registry, by entry name.
    ByName(Vec<Option<u32>>),
    /// 26.4 has no flowing fluids.
    Fluid,
    // TODO: game event, potion and point of interest ids are not remapped yet
    Unchanged,
}

impl IdMap {
    fn new(key: RegistryKey, version: JavaMinecraftVersion) -> Self {
        match key {
            RegistryKey::Block => Self::Block(BlockIds::new(version)),
            RegistryKey::Item => Self::Item,
            RegistryKey::EntityType => Self::EntityType,
            RegistryKey::Fluid if version < JavaMinecraftVersion::V_26_4 => Self::Fluid,
            _ => id_remap_or_drop(key.identifier_string(), version)
                .map_or(Self::Unchanged, Self::ByName),
        }
    }

    /// 26.4 id of an entry name, for the tags 26.4 no longer has.
    fn current_id(key: RegistryKey, name: &str) -> Option<u32> {
        match key {
            RegistryKey::Block => Block::from_name(name).map(|block| u32::from(block.id.as_u16())),
            RegistryKey::Item => Item::from_registry_key(name).map(|item| u32::from(item.id)),
            RegistryKey::EntityType => {
                EntityType::from_name(name).map(|entity| u32::from(entity.id))
            }
            _ => current_names(key.identifier_string())?
                .iter()
                .position(|n| *n == name)
                .map(|i| i as u32),
        }
    }

    fn get(&self, id: u32, version: JavaMinecraftVersion) -> Option<u32> {
        match self {
            Self::Block(blocks) => blocks.as_ref()?.get(id),
            // Unmapped items become air, which no tag holds
            Self::Item => {
                Some(u32::from(remap_item_id_for_version(id as u16, version))).filter(|&id| id != 0)
            }
            Self::EntityType => Some(u32::from(remap_entity_id_for_version(id as u16, version))),
            Self::ByName(table) => table.get(id as usize).copied().flatten(),
            Self::Fluid => match id {
                WATER => Some(OLD_WATER),
                LAVA => Some(OLD_LAVA),
                _ => Some(id),
            },
            Self::Unchanged => Some(id),
        }
    }

    /// The client's entries for `id` in `tag`.
    fn entries(
        &self,
        tag: &str,
        id: u32,
        version: JavaMinecraftVersion,
    ) -> impl Iterator<Item = u32> {
        let flowing = match (self, id) {
            (Self::Fluid, WATER) => Some(OLD_FLOWING_WATER),
            (Self::Fluid, LAVA) => Some(OLD_FLOWING_LAVA),
            _ => None,
        };
        self.get(id, version)
            .into_iter()
            .chain(flowing.filter(|_| !SOURCE_FLUID_TAGS.contains(&tag)))
    }
}

/// 26.4's fluid ids.
const WATER: u32 = 1;
const LAVA: u32 = 2;

/// Fluid ids before 26.4, when a flowing fluid was its own entry.
const OLD_FLOWING_WATER: u32 = 1;
const OLD_WATER: u32 = 2;
const OLD_FLOWING_LAVA: u32 = 3;
const OLD_LAVA: u32 = 4;

/// Fluid tags that had no flowing fluids before 26.4.
const SOURCE_FLUID_TAGS: &[&str] = &[
    "minecraft:axolotl_tries_to_find",
    "minecraft:bubble_column_can_occupy",
    "minecraft:dolphin_tries_to_find",
    "minecraft:frog_tries_to_find_land_near",
    "minecraft:supports_frogspawn",
    "minecraft:supports_lily_pad",
];

const NON_FLAMMABLE_WOOD_BLOCKS: &[&str] = &[
    "warped_stem",
    "stripped_warped_stem",
    "warped_hyphae",
    "stripped_warped_hyphae",
    "crimson_stem",
    "stripped_crimson_stem",
    "crimson_hyphae",
    "stripped_crimson_hyphae",
    "crimson_planks",
    "warped_planks",
    "crimson_slab",
    "warped_slab",
    "crimson_pressure_plate",
    "warped_pressure_plate",
    "crimson_fence",
    "warped_fence",
    "crimson_trapdoor",
    "warped_trapdoor",
    "crimson_fence_gate",
    "warped_fence_gate",
    "crimson_stairs",
    "warped_stairs",
    "crimson_button",
    "warped_button",
    "crimson_door",
    "warped_door",
    "crimson_sign",
    "warped_sign",
    "crimson_wall_sign",
    "warped_wall_sign",
];

const DIRT_LIKE_BLOCKS: &[&str] = &["dirt", "grass_block", "podzol", "coarse_dirt", "mycelium"];

/// ViaBackwards `TagRewriter` tag renames for pre-1.19 clients.
fn rename_tag(key: RegistryKey, tag: &str, version: JavaMinecraftVersion) -> &str {
    if version < JavaMinecraftVersion::V_1_19 {
        match (key, tag) {
            (RegistryKey::Block | RegistryKey::Item, "minecraft:wool_carpets") => {
                return "minecraft:carpets";
            }
            (RegistryKey::Item, "minecraft:dampens_vibrations") => {
                return "minecraft:occludes_vibration_signals";
            }
            (RegistryKey::Block, "minecraft:polar_bears_spawnable_on_alternate") => {
                return "minecraft:polar_bears_spawnable_on_in_frozen_ocean";
            }
            _ => {}
        }
    }
    if version < JavaMinecraftVersion::V_1_18
        && key == RegistryKey::Block
        && tag == "minecraft:lava_pool_stone_cannot_replace"
    {
        return "minecraft:lava_pool_stone_replaceables";
    }
    tag
}

fn pre_1_19_missing_tags(
    key: RegistryKey,
    version: JavaMinecraftVersion,
) -> Vec<(&'static str, &'static [&'static str])> {
    let mut out = Vec::new();
    if key == RegistryKey::Block {
        if version < JavaMinecraftVersion::V_1_19 {
            out.push(("minecraft:non_flammable_wood", NON_FLAMMABLE_WOOD_BLOCKS));
        }
        if version < JavaMinecraftVersion::V_1_15 {
            out.push(("minecraft:dirt_like", DIRT_LIKE_BLOCKS));
        }
    }
    out
}

/// Keeps the registries the client knows, with the entries as the client's ids (ViaBackwards
/// `TagRewriter`). Blocks the client lacks become their substitute, other missing entries are
/// dropped. Tags of the client's version that 26.4 no longer has are added back.
pub fn update_tags_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let count = payload.get_var_int().ok()?.0;
    let mut kept = 0;
    let mut body = Vec::new();
    for _ in 0..count {
        let name = payload.get_str_borrowed().ok()?;
        let key = RegistryKey::from_string(name.strip_prefix("minecraft:").unwrap_or(name))
            .filter(|key| key.is_valid_for_version(version));
        let mut tags = Vec::new();
        let tag_count = payload.get_var_int().ok()?.0;
        for _ in 0..tag_count {
            let tag = payload.get_str_borrowed().ok()?;
            let entries = payload
                .get_list(|read| Ok(read.get_var_int()?.0 as u32))
                .ok()?;
            tags.push((tag, entries));
        }
        let Some(key) = key else { continue };

        let ids = IdMap::new(key, version);
        let registry = key.identifier_string();
        let tags = tags
            .into_iter()
            .map(|(tag, entries)| (rename_tag(key, tag, version), entries));
        let missing = missing_tags(version)
            .iter()
            .filter(|(missing_registry, _, _)| *missing_registry == registry)
            .map(|(_, tag, names)| (*tag, *names))
            .chain(pre_1_19_missing_tags(key, version))
            .map(|(tag, names)| {
                let entries = names
                    .iter()
                    .filter_map(|name| IdMap::current_id(key, name))
                    .collect();
                (tag, entries)
            });
        let tags: Vec<_> = tags.chain(missing).collect();

        kept += 1;
        body.write_string(name).ok()?;
        body.write_var_int(&VarInt(tags.len() as i32)).ok()?;
        for (tag, entries) in tags {
            let entries: Vec<_> = entries
                .into_iter()
                .flat_map(|id| ids.entries(tag, id, version))
                .collect();
            body.write_string(tag).ok()?;
            body.write_list(&entries, |out, &id| out.write_var_int(&VarInt(id as i32)))
                .ok()?;
        }
    }

    let mut out = Vec::new();
    out.write_var_int(&VarInt(kept)).ok()?;
    out.extend_from_slice(&body);
    Some(out)
}

eras! {
    /// How the client receives tags.
    pub enum TagsFormat {
        /// No tags packet.
        None = V_1_7_2,
        /// Fixed categories without names: blocks, items, fluids.
        Categories = V_1_13,
        /// Entity types added to the fixed categories.
        EntityCategories = V_1_14,
        /// Named registries.
        Named = V_1_17,
        /// Sent in the configuration state.
        Configuration = V_1_20_2,
    }
}

/// Registries of the fixed layout before 1.17, in order. Entity types since 1.14.
const LEGACY_CATEGORIES: [&str; 4] = [
    "minecraft:block",
    "minecraft:item",
    "minecraft:fluid",
    "minecraft:entity_type",
];

/// Play UPDATE_TAGS. Before 1.17 the registries are the fixed [`LEGACY_CATEGORIES`] without
/// their names.
pub fn play_update_tags_from_current(
    payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let format = TagsFormat::of(version);
    let translated = update_tags_from_current(payload, version)?;
    if format >= TagsFormat::Named {
        return Some(translated);
    }

    // Each registry's tag list, which is the category layout as is.
    let mut registries = HashMap::new();
    let mut reader = &translated[..];
    for _ in 0..reader.get_var_int().ok()?.0 {
        let name = reader.get_str_borrowed().ok()?;
        let start = reader;
        for _ in 0..reader.get_var_int().ok()?.0 {
            let _ = reader.get_str_borrowed().ok()?;
            let _ = reader.get_list(|read| read.get_var_int()).ok()?;
        }
        registries.insert(name, &start[..start.len() - reader.len()]);
    }

    let categories = if format == TagsFormat::EntityCategories {
        &LEGACY_CATEGORIES[..]
    } else {
        &LEGACY_CATEGORIES[..3]
    };
    let mut out = Vec::new();
    for category in categories {
        match registries.get(category) {
            Some(tags) => out.extend_from_slice(tags),
            None => out.write_var_int(&VarInt(0)).ok()?,
        }
    }
    Some(out)
}

/// Before 1.20.2 there is no configuration state, so vanilla sends the tags in play right
/// after the join packet. `None` for clients that get them in configuration or have none.
pub fn join_tags(version: JavaMinecraftVersion) -> Option<Vec<u8>> {
    if matches!(
        TagsFormat::of(version),
        TagsFormat::None | TagsFormat::Configuration
    ) {
        return None;
    }
    let mut current = Vec::new();
    CUpdateTagsPlay::new(pumpkin_data::tag::RegistryKey::NETWORK_KEYS)
        .write_packet_data(&mut current, &pumpkin_data::packet::CURRENT_MC_VERSION)
        .ok()?;
    play_update_tags_from_current(&current, version)
}

#[cfg(test)]
mod tests {
    use pumpkin_protocol::java::client::config::CUpdateTags;

    use super::*;

    fn registries(mut payload: &[u8]) -> Vec<String> {
        let count = payload.get_var_int().unwrap().0;
        let mut names = Vec::new();
        for _ in 0..count {
            names.push(payload.get_str_borrowed().unwrap().to_string());
            for _ in 0..payload.get_var_int().unwrap().0 {
                let _ = payload.get_str_borrowed().unwrap();
                for _ in 0..payload.get_var_int().unwrap().0 {
                    let _ = payload.get_var_int().unwrap();
                }
            }
        }
        names
    }

    fn current() -> Vec<u8> {
        let mut current = Vec::new();
        CUpdateTags::new(pumpkin_data::tag::RegistryKey::NETWORK_KEYS)
            .write_packet_data(&mut current, &pumpkin_data::packet::CURRENT_MC_VERSION)
            .unwrap();
        current
    }

    #[test]
    fn join_tags_only_before_the_configuration_state() {
        assert!(join_tags(JavaMinecraftVersion::V_1_12_2).is_none());
        assert!(join_tags(JavaMinecraftVersion::V_1_13).is_some());
        assert!(join_tags(JavaMinecraftVersion::V_1_20).is_some());
        assert!(join_tags(JavaMinecraftVersion::V_1_20_2).is_none());
    }

    /// 1.14 - 1.16: block, item, fluid and entity type lists, no registry names.
    #[test]
    fn legacy_play_tags_are_the_fixed_categories() {
        let mut payload = &join_tags(JavaMinecraftVersion::V_1_16_4).unwrap()[..];
        for _ in 0..4 {
            for _ in 0..payload.get_var_int().unwrap().0 {
                let tag = payload.get_str_borrowed().unwrap();
                assert!(!tag.is_empty());
                let _ = payload.get_list(|read| read.get_var_int()).unwrap();
            }
        }
        assert!(payload.is_empty());
    }

    /// 26.4's lava has the id of older clients' water.
    #[test]
    fn fluid_tags_get_the_flowing_fluids_back() {
        for version in [
            JavaMinecraftVersion::V_1_13,
            JavaMinecraftVersion::V_1_20,
            JavaMinecraftVersion::V_1_21_4,
            JavaMinecraftVersion::V_26_3,
        ] {
            let payload = update_tags_from_current(&current(), version).unwrap();
            let mut read = payload.as_slice();
            let mut fluids = HashMap::new();
            for _ in 0..read.get_var_int().unwrap().0 {
                let registry = read.get_str_borrowed().unwrap();
                for _ in 0..read.get_var_int().unwrap().0 {
                    let tag = read.get_str_borrowed().unwrap();
                    let entries = read.get_list(|read| Ok(read.get_var_int()?.0)).unwrap();
                    if registry == "minecraft:fluid" {
                        fluids.insert(tag, entries);
                    }
                }
            }
            assert_eq!(fluids["minecraft:water"], [2, 1], "{version:?}");
            assert_eq!(fluids["minecraft:lava"], [4, 3], "{version:?}");
            assert_eq!(fluids["minecraft:supports_lily_pad"], [2], "{version:?}");
        }
    }

    #[test]
    fn timeline_tags_only_reach_1_21_11_and_later() {
        let timeline = "minecraft:timeline".to_string();
        let old = update_tags_from_current(&current(), JavaMinecraftVersion::V_1_21_9).unwrap();
        assert!(!registries(&old).contains(&timeline));
        let new = update_tags_from_current(&current(), JavaMinecraftVersion::V_1_21_11).unwrap();
        assert!(registries(&new).contains(&timeline));
    }
}
