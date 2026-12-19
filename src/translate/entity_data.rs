//! Entity data: SET_ENTITY_DATA, and the entity types its field ids depend on.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use pumpkin_data::{
    entity::EntityType, meta_data_type::MetaDataType, packet::CURRENT_MC_VERSION,
    particle::Particle,
};
use pumpkin_protocol::{
    VarInt,
    codec::item_stack_seralizer::ItemStackSerializer,
    ser::{NetworkReadExt, NetworkReadSliceExt, NetworkWriteExt},
};
use pumpkin_util::version::JavaMinecraftVersion;

use crate::legacy::{LegacyWriteExt, particle::ParticleOptionsLayout};
use crate::remap::painting_variant_id_remap::remap_painting_variant_id_for_version;
use crate::translate::{
    block::remap_state,
    item::write_item_for_version,
    particle::write_particle,
    registry::{current_names, id_remap},
};

pub struct EntityDataTables {
    /// Client serializer id by 26.4 serializer id, -1 where the client lacks it.
    pub serializers: &'static [i8],
    /// 26.4 entity name and the client field id by 26.4 field id, 255 where the client lacks it.
    pub fields: &'static [(&'static str, &'static [u8])],
}

include!(concat!(env!("OUT_DIR"), "/entity_data.rs"));

eras! {
    pub enum EntityDataFormat {
        // TODO: field ids before 1.14
        Unsupported = V_1_7_2,
        V1_14 = V_1_14,
        V1_15 = V_1_15,
        V1_16 = V_1_16,
        V1_16_2 = V_1_16_2,
        V1_17 = V_1_17,
        V1_19 = V_1_19,
        V1_19_3 = V_1_19_3,
        V1_19_4 = V_1_19_4,
        V1_20_2 = V_1_20_2,
        V1_20_3 = V_1_20_3,
        V1_20_5 = V_1_20_5,
        V1_21 = V_1_21,
        V1_21_2 = V_1_21_2,
        V1_21_4 = V_1_21_4,
        V1_21_5 = V_1_21_5,
        V1_21_6 = V_1_21_6,
        V1_21_7 = V_1_21_7,
        V1_21_9 = V_1_21_9,
        V1_21_11 = V_1_21_11,
        V26_1 = V_26_1,
        V26_2 = V_26_2,
        V26_3 = V_26_3,
        /// Core's own ids.
        V26_4 = V_26_4,
    }
}

fn tables_for(version: JavaMinecraftVersion) -> Option<&'static EntityDataTables> {
    use EntityDataFormat as F;
    Some(match EntityDataFormat::of(version) {
        F::Unsupported | F::V26_4 => return None,
        F::V1_14 => &ENTITY_DATA_1_14,
        F::V1_15 => &ENTITY_DATA_1_15,
        F::V1_16 => &ENTITY_DATA_1_16,
        F::V1_16_2 => &ENTITY_DATA_1_16_2,
        F::V1_17 => &ENTITY_DATA_1_17,
        F::V1_19 => &ENTITY_DATA_1_19,
        F::V1_19_3 => &ENTITY_DATA_1_19_3,
        F::V1_19_4 => &ENTITY_DATA_1_19_4,
        F::V1_20_2 => &ENTITY_DATA_1_20_2,
        F::V1_20_3 => &ENTITY_DATA_1_20_3,
        F::V1_20_5 => &ENTITY_DATA_1_20_5,
        F::V1_21 => &ENTITY_DATA_1_21,
        F::V1_21_2 => &ENTITY_DATA_1_21_2,
        F::V1_21_4 => &ENTITY_DATA_1_21_4,
        F::V1_21_5 => &ENTITY_DATA_1_21_5,
        F::V1_21_6 => &ENTITY_DATA_1_21_6,
        F::V1_21_7 => &ENTITY_DATA_1_21_7,
        F::V1_21_9 => &ENTITY_DATA_1_21_9,
        F::V1_21_11 => &ENTITY_DATA_1_21_11,
        F::V26_1 => &ENTITY_DATA_26_1,
        F::V26_2 => &ENTITY_DATA_26_2,
        F::V26_3 => &ENTITY_DATA_26_3,
    })
}

/// 26.4 entity type of each entity sent to an older client, by client and entity id.
/// Pumpkin never reuses ids.
static ENTITY_TYPES: LazyLock<Mutex<HashMap<u128, HashMap<i32, u16>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

thread_local! {
    /// Client whose packet is being translated.
    static VIEWER: Cell<u128> = const { Cell::new(0) };
}

/// Runs `translate` for a packet sent to `viewer`.
pub fn for_viewer<T>(viewer: u128, translate: impl FnOnce() -> T) -> T {
    let previous = VIEWER.replace(viewer);
    let result = translate();
    VIEWER.set(previous);
    result
}

/// Starts tracking the entities of a client that joined.
pub fn join_viewer(viewer: u128) {
    let mut types = ENTITY_TYPES.lock().unwrap_or_else(PoisonError::into_inner);
    types.entry(viewer).or_default();
}

/// Forgets the entities of a client that left.
pub fn forget_viewer(viewer: u128) {
    let mut types = ENTITY_TYPES.lock().unwrap_or_else(PoisonError::into_inner);
    types.remove(&viewer);
}

/// Remembers the type of an entity spawned for an older client.
/// Only for joined clients, so a packet translated after leave can't bring one back.
pub fn track_spawn(entity_id: i32, entity_type: u16) {
    let mut types = ENTITY_TYPES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(viewed) = types.get_mut(&VIEWER.get()) {
        viewed.insert(entity_id, entity_type);
    }
}

/// REMOVE_ENTITIES: forgets the removed entity types.
pub fn remove_entities_from_current(
    payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let mut read = payload;
    let ids = read.get_list(|read| read.get_var_int()).ok()?;
    let mut types = ENTITY_TYPES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(viewed) = types.get_mut(&VIEWER.get()) {
        for &VarInt(id) in &ids {
            viewed.remove(&id);
        }
    }
    if version <= JavaMinecraftVersion::V_1_7_6 {
        if ids.is_empty() {
            return None;
        }
        let count = ids.len().min(u8::MAX as usize);
        let mut out = Vec::with_capacity(1 + count * 4);
        out.write_u8(count as u8).ok()?;
        for VarInt(id) in ids.into_iter().take(count) {
            out.write_i32_be(id).ok()?;
        }
        return Some(out);
    }
    if version == JavaMinecraftVersion::V_1_17 {
        let first = ids.first()?;
        let mut out = Vec::new();
        out.write_var_int(first).ok()?;
        return Some(out);
    }
    Some(payload.to_vec())
}

fn entity_type(entity_id: i32) -> Option<u16> {
    let types = ENTITY_TYPES.lock().unwrap_or_else(PoisonError::into_inner);
    types.get(&VIEWER.get())?.get(&entity_id).copied()
}

fn copy(read: &mut &[u8], len: usize, out: &mut Vec<u8>) -> Option<()> {
    let (value, rest) = read.split_at_checked(len)?;
    out.extend_from_slice(value);
    *read = rest;
    Some(())
}

fn copy_var_int(read: &mut &[u8], out: &mut Vec<u8>) -> Option<()> {
    out.write_var_int(&read.get_var_int().ok()?).ok()
}

fn copy_optional(
    read: &mut &[u8],
    out: &mut Vec<u8>,
    value: impl FnOnce(&mut &[u8], &mut Vec<u8>) -> Option<()>,
) -> Option<()> {
    let present = read.get_bool().ok()?;
    out.write_bool(present).ok()?;
    if present { value(read, out) } else { Some(()) }
}

fn write_component(
    read: &mut &[u8],
    version: JavaMinecraftVersion,
    out: &mut Vec<u8>,
) -> Option<()> {
    let component = read.get_component(&CURRENT_MC_VERSION).ok()?;
    out.write_component_legacy(&component, &version).ok()
}

/// 26.4 pose id as the client's. Poses it lacks become standing.
fn remap_pose(pose: i32, version: JavaMinecraftVersion) -> i32 {
    const STANDING: i32 = 0;
    const DYING: i32 = 7;
    const SITTING: i32 = 10;

    match pose {
        // Long jumping came before it
        DYING if version < JavaMinecraftVersion::V_1_17 => DYING - 1,
        6.. if version < JavaMinecraftVersion::V_1_17 => STANDING,
        8.. if version < JavaMinecraftVersion::V_1_19 => STANDING,
        SITTING if version < JavaMinecraftVersion::V_1_19_3 => STANDING,
        11..=14 if version < JavaMinecraftVersion::V_1_19_3 => pose - 1,
        15.. if version < JavaMinecraftVersion::V_1_20_3 => STANDING,
        _ => pose,
    }
}

/// Entries of the variant registries that were built in before 1.21.5, in id order. Cats had the
/// same ids before 1.19, when the variant was a plain number.
const BUILT_IN_CAT_VARIANTS: &[&str] = &[
    "tabby",
    "black",
    "red",
    "siamese",
    "british_shorthair",
    "calico",
    "persian",
    "ragdoll",
    "white",
    "jellie",
    "all_black",
];
const BUILT_IN_FROG_VARIANTS: &[&str] = &["temperate", "warm", "cold"];

/// The color of effect particles before 1.20.5: the mix of all of them, 0 without any.
fn effect_color(read: &mut &[u8]) -> Option<i32> {
    let mut sum = [0; 3];
    let mut colors = 0;
    for _ in 0..read.get_var_int().ok()?.0 {
        let id = read.get_var_int().ok()?.0;
        let particle = Particle::from_id(u16::try_from(id).ok()?)?;
        if particle == Particle::EntityEffect {
            let [_, rgb @ ..] = read.get_i32_be().ok()?.to_be_bytes();
            for (sum, channel) in sum.iter_mut().zip(rgb) {
                *sum += i32::from(channel);
            }
            colors += 1;
        } else {
            ParticleOptionsLayout::of(particle).skip(read).ok()?;
        }
    }
    if colors == 0 {
        return Some(0);
    }
    let [red, green, blue] = sum.map(|channel| channel / colors);
    Some(red << 16 | green << 8 | blue)
}

/// Synced registry holding the values of a 26.4 variant serializer.
fn variant_registry(serializer: i32) -> Option<&'static str> {
    use MetaDataType as M;
    Some(match serializer {
        id if id == M::CAT_VARIANT.id => "cat_variant",
        id if id == M::CAT_SOUND_VARIANT.id => "cat_sound_variant",
        id if id == M::COW_VARIANT.id => "cow_variant",
        id if id == M::COW_SOUND_VARIANT.id => "cow_sound_variant",
        id if id == M::WOLF_VARIANT.id => "wolf_variant",
        id if id == M::WOLF_SOUND_VARIANT.id => "wolf_sound_variant",
        id if id == M::FROG_VARIANT.id => "frog_variant",
        id if id == M::PIG_VARIANT.id => "pig_variant",
        id if id == M::PIG_SOUND_VARIANT.id => "pig_sound_variant",
        id if id == M::CHICKEN_VARIANT.id => "chicken_variant",
        id if id == M::CHICKEN_SOUND_VARIANT.id => "chicken_sound_variant",
        id if id == M::ZOMBIE_NAUTILUS_VARIANT.id => "zombie_nautilus_variant",
        _ => return None,
    })
}

fn remap_registry_id(registry: &str, id: i32, version: JavaMinecraftVersion) -> i32 {
    if version < JavaMinecraftVersion::V_1_21_5 {
        let built_in = match registry {
            "cat_variant" => Some(BUILT_IN_CAT_VARIANTS),
            "frog_variant" => Some(BUILT_IN_FROG_VARIANTS),
            _ => None,
        };
        if let Some(built_in) = built_in {
            let name = current_names(registry).and_then(|names| names.get(id as usize));
            let position = built_in.iter().position(|entry| Some(entry) == name);
            return position.unwrap_or(0) as i32;
        }
    }
    id_remap(registry, version, "").map_or(id, |remap| remap.get(id as u32) as i32)
}

/// Reads one 26.4 value and writes it for `version`. `None` for values that are not
/// translated yet, which ends the entry list.
fn write_value(
    serializer: i32,
    read: &mut &[u8],
    version: JavaMinecraftVersion,
    out: &mut Vec<u8>,
) -> Option<()> {
    use MetaDataType as M;
    if let Some(registry) = variant_registry(serializer) {
        let id = read.get_var_int().ok()?.0;
        return out
            .write_var_int(&VarInt(remap_registry_id(registry, id, version)))
            .ok();
    }
    match serializer {
        id if id == M::BYTE.id || id == M::BOOLEAN.id => copy(read, 1, out),
        id if id == M::FLOAT.id => copy(read, 4, out),
        id if id == M::BLOCK_POS.id => copy(read, 8, out),
        id if id == M::ROTATIONS.id || id == M::VECTOR3.id => copy(read, 12, out),
        id if id == M::QUATERNION.id => copy(read, 16, out),
        id if id == M::INT.id
            || id == M::DIRECTION.id
            || id == M::OPTIONAL_UNSIGNED_INT.id
            || id == M::SNIFFER_STATE.id
            || id == M::ARMADILLO_STATE.id
            || id == M::COPPER_GOLEM_STATE.id
            || id == M::WEATHERING_COPPER_STATE.id
            || id == M::HUMANOID_ARM.id
            || id == M::DYE_COLOR.id =>
        {
            copy_var_int(read, out)
        }
        id if id == M::LONG.id => out.write_var_long(&read.get_var_long().ok()?).ok(),
        id if id == M::STRING.id => {
            let len = read.get_var_int().ok()?;
            out.write_var_int(&len).ok()?;
            copy(read, usize::try_from(len.0).ok()?, out)
        }
        id if id == M::POSE.id => {
            let pose = remap_pose(read.get_var_int().ok()?.0, version);
            out.write_var_int(&VarInt(pose)).ok()
        }
        id if id == M::COMPONENT.id => write_component(read, version, out),
        id if id == M::OPTIONAL_COMPONENT.id => {
            copy_optional(read, out, |r, o| write_component(r, version, o))
        }
        id if id == M::OPTIONAL_BLOCK_POS.id => copy_optional(read, out, |r, o| copy(r, 8, o)),
        id if id == M::OPTIONAL_LIVING_ENTITY_REFERENCE.id => {
            copy_optional(read, out, |r, o| copy(r, 16, o))
        }
        id if id == M::OPTIONAL_GLOBAL_POS.id => copy_optional(read, out, |r, o| {
            let dimension = r.get_var_int().ok()?;
            o.write_var_int(&dimension).ok()?;
            copy(r, usize::try_from(dimension.0).ok()?, o)?;
            copy(r, 8, o)
        }),
        // 0 is empty, so no remap needed
        id if id == M::BLOCK_STATE.id || id == M::OPTIONAL_BLOCK_STATE.id => {
            let state = read.get_var_int().ok()?.0 as u32;
            out.write_var_int(&VarInt(remap_state(state, version) as i32))
                .ok()
        }
        id if id == M::ITEM_STACK.id => {
            let stack = ItemStackSerializer::read(read).ok()?.to_stack();
            write_item_for_version(&stack, version, out).ok()
        }
        id if id == M::PARTICLE.id => write_particle(read, version, out),
        id if id == M::PARTICLES.id && version < JavaMinecraftVersion::V_1_20_5 => {
            out.write_var_int(&VarInt(effect_color(read)?)).ok()
        }
        id if id == M::PARTICLES.id => {
            let count = read.get_var_int().ok()?;
            out.write_var_int(&count).ok()?;
            for _ in 0..count.0 {
                write_particle(read, version, out)?;
            }
            Some(())
        }
        // Type and profession are built-in registries that kept their order
        id if id == M::VILLAGER_DATA.id => {
            for _ in 0..3 {
                copy_var_int(read, out)?;
            }
            Some(())
        }
        // 0 is an inline variant
        id if id == M::PAINTING_VARIANT.id => {
            let holder = read.get_var_int().ok()?.0;
            if holder == 0 {
                return None;
            }
            if version < JavaMinecraftVersion::V_1_21 {
                // A plain id of a built-in registry
                let id = remap_painting_variant_id_for_version(holder as u32 - 1, version);
                return out.write_var_int(&VarInt(id as i32)).ok();
            }
            let id = remap_registry_id("painting_variant", holder - 1, version);
            out.write_var_int(&VarInt(id + 1)).ok()
        }
        // TODO: resolvable profiles and inline painting variants
        _ => None,
    }
}

/// SET_ENTITY_DATA: the client's field and serializer ids, dropping fields it lacks.
/// Entries after a value that cannot be translated yet are dropped.
pub fn set_entity_data_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let tables = tables_for(version)?;
    let entity_id = payload.get_var_int().ok()?;
    let name = EntityType::from_raw(entity_type(entity_id.0)?)?.resource_name;
    let fields = tables
        .fields
        .binary_search_by_key(&name, |(entity, _)| entity)
        .map(|i| tables.fields[i].1)
        .ok()?;

    let mut out = Vec::with_capacity(payload.len() + 5);
    out.write_var_int(&entity_id).ok()?;
    let mut value = Vec::new();
    loop {
        let index = payload.get_u8().ok()?;
        if index == u8::MAX {
            break;
        }
        let serializer = payload.get_var_int().ok()?.0;
        value.clear();
        if write_value(serializer, &mut payload, version, &mut value).is_none() {
            break;
        }
        let field = fields.get(usize::from(index)).copied().unwrap_or(u8::MAX);
        let client_serializer = tables
            .serializers
            .get(serializer as usize)
            .copied()
            .unwrap_or(-1);
        if field == u8::MAX || client_serializer < 0 {
            continue;
        }
        out.push(field);
        out.write_var_int(&VarInt(i32::from(client_serializer)))
            .ok()?;
        out.extend_from_slice(&value);
    }
    out.push(u8::MAX);
    Some(out)
}

#[cfg(test)]
mod waterfall;

#[cfg(test)]
mod tests {
    use pumpkin_data::{item::Item, item_stack::ItemStack, tracked_data};
    use pumpkin_util::text::TextComponent;

    use super::*;

    const V1_21_11: JavaMinecraftVersion = JavaMinecraftVersion::V_1_21_11;

    fn entry(index: u8, serializer: MetaDataType, value: &[u8], out: &mut Vec<u8>) {
        out.push(index);
        out.write_var_int(&VarInt(serializer.id)).unwrap();
        out.extend_from_slice(value);
    }

    #[test]
    fn ageable_fields_shift_and_age_locked_is_dropped() {
        join_viewer(0);
        track_spawn(-7, EntityType::COW.id);
        let mut current = Vec::new();
        current.write_var_int(&VarInt(-7)).unwrap();
        // Shared flags, baby, age locked, health
        entry(0, MetaDataType::BYTE, &[0x20], &mut current);
        entry(16, MetaDataType::BOOLEAN, &[1], &mut current);
        entry(17, MetaDataType::BOOLEAN, &[1], &mut current);
        entry(9, MetaDataType::FLOAT, &10.0f32.to_be_bytes(), &mut current);
        current.push(u8::MAX);

        let mut expected = Vec::new();
        expected.write_var_int(&VarInt(-7)).unwrap();
        expected.extend_from_slice(&[0, 0, 0x20, 16, 8, 1, 9, 3]);
        expected.extend_from_slice(&10.0f32.to_be_bytes());
        expected.push(u8::MAX);
        assert_eq!(
            set_entity_data_from_current(&current, V1_21_11),
            Some(expected)
        );
    }

    #[test]
    fn item_entity_keeps_its_stack_field() {
        join_viewer(0);
        track_spawn(-8, EntityType::ITEM.id);
        assert_eq!(tracked_data::item::ITEM.id.0, 8);
        let tables = tables_for(V1_21_11).unwrap();
        let (_, fields) = tables.fields.iter().find(|(e, _)| *e == "item").unwrap();
        assert_eq!(fields[8], 8);
        // 26.3's humanoid arm was 1.21.11's arm (38)
        assert_eq!(
            tables.serializers[MetaDataType::HUMANOID_ARM.id as usize],
            38
        );
        assert_eq!(tables.serializers[MetaDataType::DYE_COLOR.id as usize], -1);
    }

    /// `entries` of an entity as its 26.4 packet, translated for `version`.
    fn translated(
        entity: &EntityType,
        entries: &[(u8, MetaDataType, Vec<u8>)],
        version: JavaMinecraftVersion,
    ) -> Vec<u8> {
        join_viewer(0);
        let entity_id = -100 - i32::from(entity.id);
        track_spawn(entity_id, entity.id);
        let mut current = Vec::new();
        current.write_var_int(&VarInt(entity_id)).unwrap();
        let id_len = current.len();
        for (index, serializer, value) in entries {
            entry(*index, *serializer, value, &mut current);
        }
        current.push(u8::MAX);
        set_entity_data_from_current(&current, version).unwrap()[id_len..].to_vec()
    }

    #[test]
    fn dropped_items_reach_clients_since_1_14() {
        let stack = ItemStack::new(3, &Item::STONE);
        let mut value = Vec::new();
        ItemStackSerializer::from(stack.clone())
            .write(&mut value)
            .unwrap();
        for (version, field, serializer) in [
            (JavaMinecraftVersion::V_1_14, 7, 6),
            (JavaMinecraftVersion::V_1_16_4, 7, 6),
            (JavaMinecraftVersion::V_1_17, 8, 6),
            (JavaMinecraftVersion::V_1_19_3, 8, 7),
            (JavaMinecraftVersion::V_1_20, 8, 7),
            (JavaMinecraftVersion::V_1_20_5, 8, 7),
        ] {
            let mut expected = vec![field, serializer];
            write_item_for_version(&stack, version, &mut expected).unwrap();
            expected.push(u8::MAX);
            let entries = [(8, MetaDataType::ITEM_STACK, value.clone())];
            assert_eq!(
                translated(&EntityType::ITEM, &entries, version),
                expected,
                "{version:?}"
            );
        }
    }

    #[test]
    fn mobs_keep_their_state_before_1_21() {
        let name = {
            let mut name = vec![1];
            name.write_component(&TextComponent::text("Bo"), &CURRENT_MC_VERSION)
                .unwrap();
            name
        };
        // Custom name, pose, ticks frozen, health, baby
        let entries = [
            (2, MetaDataType::OPTIONAL_COMPONENT, name),
            (6, MetaDataType::POSE, vec![7]),
            (7, MetaDataType::INT, vec![5]),
            (9, MetaDataType::FLOAT, 4.0f32.to_be_bytes().to_vec()),
            (16, MetaDataType::BOOLEAN, vec![1]),
        ];
        for (version, expected_tail) in [
            // No frozen ticks, and dying is one lower
            (
                JavaMinecraftVersion::V_1_16_4,
                vec![6, 18, 6, 8, 2, 0x40, 0x80, 0, 0, 15, 7, 1, u8::MAX],
            ),
            (
                JavaMinecraftVersion::V_1_20,
                vec![6, 20, 7, 7, 1, 5, 9, 3, 0x40, 0x80, 0, 0, 16, 8, 1, u8::MAX],
            ),
        ] {
            let mut expected = vec![
                2,
                if version < JavaMinecraftVersion::V_1_19_3 {
                    5
                } else {
                    6
                },
                1,
            ];
            expected
                .write_component_legacy(&TextComponent::text("Bo"), &version)
                .unwrap();
            expected.extend(expected_tail);
            assert_eq!(
                translated(&EntityType::COW, &entries, version),
                expected,
                "{version:?}"
            );
        }
    }

    #[test]
    fn poses_the_client_lacks_are_standing() {
        use JavaMinecraftVersion as V;
        for (version, poses) in [
            (V::V_1_16_4, [5, 0, 6, 0, 0, 0, 0]),
            (V::V_1_18_2, [5, 6, 7, 0, 0, 0, 0]),
            (V::V_1_19_1, [5, 6, 7, 8, 0, 13, 0]),
            (V::V_1_20_2, [5, 6, 7, 8, 10, 14, 0]),
            (V::V_1_20_5, [5, 6, 7, 8, 10, 14, 15]),
        ] {
            let client = [5, 6, 7, 8, 10, 14, 15].map(|pose| remap_pose(pose, version));
            assert_eq!(client, poses, "{version:?}");
        }
    }

    /// Cats had their variant as a number before 1.19, and in another order until 1.21.5.
    #[test]
    fn cat_variants_have_their_built_in_ids() {
        let names = current_names("cat_variant").unwrap();
        let siamese = names.iter().position(|name| *name == "siamese").unwrap() as u8;
        let index = tracked_data::cat::VARIANT_ID.id.0;
        let entries = [(index, MetaDataType::CAT_VARIANT, vec![siamese])];
        for (version, expected) in [
            (JavaMinecraftVersion::V_1_18_2, [19, 1, 3, u8::MAX]),
            (JavaMinecraftVersion::V_1_21_4, [19, 22, 3, u8::MAX]),
        ] {
            assert_eq!(
                translated(&EntityType::CAT, &entries, version),
                expected,
                "{version:?}"
            );
        }
    }

    #[test]
    fn effect_particles_are_one_color_before_1_20_5() {
        let mut particles = vec![2];
        for color in [0xFF10_2030_u32, 0xFF30_4050] {
            particles
                .write_var_int(&VarInt(Particle::EntityEffect as i32))
                .unwrap();
            particles.extend_from_slice(&color.to_be_bytes());
        }
        let mut expected = vec![10, 1];
        expected.write_var_int(&VarInt(0x20_3040)).unwrap();
        expected.push(u8::MAX);
        let entries = [(10, MetaDataType::PARTICLES, particles)];
        assert_eq!(
            translated(&EntityType::COW, &entries, JavaMinecraftVersion::V_1_20),
            expected
        );
    }

    /// The fields moved and the arm became its own type in 1.21.11.
    #[test]
    fn players_keep_their_skin_layers_and_main_arm() {
        let entries = [
            (15, MetaDataType::HUMANOID_ARM, vec![1]),
            (16, MetaDataType::BYTE, vec![0x7F]),
        ];
        for (version, expected) in [
            (JavaMinecraftVersion::V_1_16_4, [17, 0, 1, 16, 0, 0x7F, 255]),
            (JavaMinecraftVersion::V_1_21_4, [18, 0, 1, 17, 0, 0x7F, 255]),
            (JavaMinecraftVersion::V_1_21_9, [15, 0, 1, 16, 0, 0x7F, 255]),
        ] {
            assert_eq!(
                translated(&EntityType::PLAYER, &entries, version),
                expected,
                "{version:?}"
            );
        }
    }

    #[test]
    fn tracking_is_per_viewer_and_forgotten_on_leave() {
        join_viewer(1);
        for_viewer(1, || track_spawn(-9, EntityType::COW.id));
        assert_eq!(for_viewer(1, || entity_type(-9)), Some(EntityType::COW.id));
        assert_eq!(for_viewer(2, || entity_type(-9)), None);
        forget_viewer(1);
        assert_eq!(for_viewer(1, || entity_type(-9)), None);
        // A spawn translated after leave is not tracked again.
        for_viewer(1, || track_spawn(-9, EntityType::COW.id));
        assert_eq!(for_viewer(1, || entity_type(-9)), None);
    }
}
