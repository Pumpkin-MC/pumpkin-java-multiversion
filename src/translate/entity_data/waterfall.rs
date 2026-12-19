//! Regression tests for the tables `build.rs` derives step by step from 26.4 down to 1.7:
//! every version and entity, against the fields that version's own jar reports.

use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::Path,
};

use pumpkin_util::version::JavaMinecraftVersion as V;
use serde::Deserialize;

use super::{EntityDataTables, WatcherField, tables_for, watcher_for};

const VERSIONS: &[(&str, V)] = &[
    ("1_9", V::V_1_9),
    ("1_10", V::V_1_10),
    ("1_11", V::V_1_11),
    ("1_11_1", V::V_1_11_1),
    ("1_12", V::V_1_12),
    ("1_13", V::V_1_13),
    ("1_13_1", V::V_1_13_1),
    ("1_14", V::V_1_14),
    ("1_15", V::V_1_15),
    ("1_16", V::V_1_16),
    ("1_16_2", V::V_1_16_2),
    ("1_17", V::V_1_17),
    ("1_19", V::V_1_19),
    ("1_19_3", V::V_1_19_3),
    ("1_19_4", V::V_1_19_4),
    ("1_20_2", V::V_1_20_2),
    ("1_20_3", V::V_1_20_3),
    ("1_20_5", V::V_1_20_5),
    ("1_21", V::V_1_21),
    ("1_21_2", V::V_1_21_2),
    ("1_21_4", V::V_1_21_4),
    ("1_21_5", V::V_1_21_5),
    ("1_21_6", V::V_1_21_6),
    ("1_21_7", V::V_1_21_7),
    ("1_21_9", V::V_1_21_9),
    ("1_21_11", V::V_1_21_11),
    ("26_1", V::V_26_1),
    ("26_2", V::V_26_2),
    ("26_3", V::V_26_3),
];

/// Before 1.9, where a field has a type and no serializer.
const WATCHER_VERSIONS: &[(&str, V)] = &[("1_7", V::V_1_7_2), ("1_8", V::V_1_8)];

/// Entities that 26.4 split or renamed: the older name and one of today's.
const OLDER_ENTITIES: &[(&str, &str)] = &[
    ("boat", "oak_boat"),
    ("chest_boat", "oak_chest_boat"),
    ("potion", "splash_potion"),
    ("zombie_pigman", "zombified_piglin"),
];

/// Client fields no 26.4 field fills, so the client keeps its default. As `field`, or as
/// `entity.field` where other entities do have it.
const UNFILLED: &[&str] = &[
    // A duration, an end time since 1.21.11
    "ANGER",
    "ANGER_TIME",
    "DATA_REMAINING_ANGER_TIME",
    // TODO: the wood, now in the entity type
    "BOAT_TYPE",
    "DATA_ID_TYPE",
    // TODO: one optional block state since 1.21.5
    "CUSTOM_BLOCK_ID",
    "CUSTOM_BLOCK_PRESENT",
    "DATA_ID_CUSTOM_DISPLAY",
    "DATA_ID_DISPLAY_BLOCK",
    // TODO: part of the particle since 1.20.5
    "DATA_COLOR",
    // TODO: names before 1.21.5, numbers since
    "mooshroom.DATA_TYPE",
    "mooshroom.TYPE",
    "salmon.VARIANT",
    // TODO: whole parrots as NBT before 1.21.9
    "DATA_SHOULDER_LEFT",
    "DATA_SHOULDER_RIGHT",
    "LEFT_SHOULDER_ENTITY",
    "RIGHT_SHOULDER_ENTITY",
    // Equipment now
    "DATA_SADDLE_ID",
    "DATA_SWAG_ID",
    "SADDLED",
    // TODO: the aggressive bit of the mob flags since 1.14
    "AGGRESSIVE",
    "ARMS_RAISED",
    // TODO: kinds of one entity before 1.11, now their own entities
    "GUARDIAN_FLAGS",
    "HORSE_TYPE",
    "SKELETON_TYPE",
    // TODO: one particle since 1.13
    "PARTICLE_PARAM_1",
    "PARTICLE_PARAM_2",
    "PARTICLE_TYPE",
    // Equipment since 1.14
    "HORSE_ARMOR",
    // Zombie villagers are their own entity since 1.11
    "DATA_CONVERTING_ID",
    // Cats since 1.14
    "ocelot.DATA_FLAGS_ID",
    "ocelot.DATA_OWNERUUID_ID",
    "ocelot.OCELOT_TYPE",
    // No longer sent to clients
    "ACTIVELY_TRAVELING",
    "DATA_ATTACH_POS_ID",
    "DATA_ID_OWNER_UUID",
    "DATA_WOLF_HEALTH_ID",
    "GOING_HOME",
    "HOME_POS",
    "LAND_BOUND",
    "TRAVELLING",
    "TRAVEL_POS",
    "TREASURE_POS",
    "end_crystal.HEALTH",
    "arrow.DATA_OWNERUUID_ID",
    "spectral_arrow.DATA_OWNERUUID_ID",
    "trident.DATA_OWNERUUID_ID",
];

#[derive(Deserialize)]
struct Field {
    id: u8,
    type_id: i8,
}

type Entities = HashMap<String, HashMap<String, Field>>;

fn load(path: &str) -> Entities {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn load_version(folder: &str) -> Entities {
    load(&format!("assets/tracked_data/{folder}_tracked_data.json"))
}

/// Every version with its table and the fields its jar reports.
fn versions() -> impl Iterator<Item = (&'static str, &'static EntityDataTables, Entities)> {
    VERSIONS
        .iter()
        .map(|(folder, version)| (*folder, tables_for(*version).unwrap(), load_version(folder)))
}

/// Today's name of an older entity.
fn current_name(entity: &str) -> &str {
    OLDER_ENTITIES
        .iter()
        .find(|(older, _)| *older == entity)
        .map_or(entity, |(_, current)| current)
}

/// Client fields of `entity` by 26.4 field id.
fn find<T>(fields: &[(&str, &'static [T])], entity: &str) -> Option<&'static [T]> {
    let entity = current_name(entity);
    let (_, fields) = fields.iter().find(|(name, _)| *name == entity)?;
    Some(*fields)
}

fn fields(tables: &EntityDataTables, entity: &str) -> Option<&'static [u8]> {
    find(tables.fields, entity)
}

fn watched(version: V, entity: &str) -> Option<&'static [Option<WatcherField>]> {
    find(watcher_for(version).unwrap(), entity)
}

/// Clients disconnect on a field with the wrong type, and ignore or crash on one they lack.
#[test]
fn translated_fields_exist_with_the_same_type() {
    let current = load("../Pumpkin/assets/tracked_data.json");
    for (folder, tables, client) in versions() {
        for (entity, client_fields) in &client {
            let Some(fields) = fields(tables, entity) else {
                continue;
            };
            let mut used = BTreeSet::new();
            for (name, field) in &current[current_name(entity)] {
                let client_id = fields[usize::from(field.id)];
                if client_id == u8::MAX {
                    continue;
                }
                let at = format!("{folder} {entity}.{name} as {client_id}");
                assert!(used.insert(client_id), "{at} is used twice");
                let client_field = client_fields.values().find(|f| f.id == client_id);
                let client_field = client_field.unwrap_or_else(|| panic!("{at} does not exist"));
                assert_eq!(
                    tables.serializers[field.type_id as usize], client_field.type_id,
                    "{at} has another type"
                );
            }
        }
    }
}

/// The client casts to the type it expects, and crashes on another one.
#[test]
fn watched_fields_exist_and_fit_the_value() {
    use pumpkin_data::meta_data_type::MetaDataType as M;
    const NUMBERS: [i8; 3] = [0, 1, 2];

    let current = load("../Pumpkin/assets/tracked_data.json");
    for &(folder, version) in WATCHER_VERSIONS {
        for (entity, client_fields) in &load_version(folder) {
            let Some(fields) = watched(version, entity) else {
                continue;
            };
            let mut used = BTreeSet::new();
            for (name, field) in &current[current_name(entity)] {
                let Some(client) = fields[usize::from(field.id)] else {
                    continue;
                };
                let (kind, id) = ((client.header >> 5) as i8, client.header & 0x1F);
                let at = format!("{folder} {entity}.{name} as {id}");
                assert!(used.insert(id), "{at} is used twice");
                assert!(
                    client_fields
                        .values()
                        .any(|f| f.id == id && f.type_id == kind),
                    "{at} does not exist"
                );
                let serializer = i32::from(field.type_id);
                let fits = match serializer {
                    _ if serializer == M::FLOAT.id => kind == 3,
                    _ if serializer == M::STRING.id
                        || serializer == M::COMPONENT.id
                        || serializer == M::OPTIONAL_COMPONENT.id
                        || serializer == M::OPTIONAL_LIVING_ENTITY_REFERENCE.id =>
                    {
                        kind == 4
                    }
                    _ if serializer == M::ITEM_STACK.id => kind == 5,
                    _ if serializer == M::ROTATIONS.id => kind == 7,
                    _ => {
                        (serializer == M::BYTE.id
                            || serializer == M::BOOLEAN.id
                            || serializer == M::INT.id
                            || serializer == M::PARTICLES.id
                            || serializer == M::VILLAGER_DATA.id
                            || serializer == M::OPTIONAL_BLOCK_STATE.id)
                            && NUMBERS.contains(&kind)
                    }
                };
                assert!(fits, "{at} has another type");
            }
        }
    }
}

/// A renamed or moved field would otherwise silently disappear in every older version.
#[test]
fn only_known_client_fields_are_unfilled() {
    let mut lost = BTreeSet::new();
    let mut unused: BTreeSet<_> = UNFILLED.iter().copied().collect();
    let tables = versions().flat_map(|(_, tables, client)| {
        client.into_iter().filter_map(|(entity, client_fields)| {
            let used = fields(tables, &entity)?.to_vec();
            Some((entity, client_fields, used))
        })
    });
    let watchers = WATCHER_VERSIONS.iter().flat_map(|&(folder, version)| {
        load_version(folder)
            .into_iter()
            .filter_map(move |(entity, client_fields)| {
                let fields = watched(version, &entity)?.iter().flatten();
                let used = fields.map(|field| field.header & 0x1F).collect();
                Some((entity, client_fields, used))
            })
    });
    for (entity, client_fields, used) in tables.chain(watchers) {
        for (name, field) in client_fields {
            if used.contains(&field.id) {
                continue;
            }
            let full_name = format!("{entity}.{name}");
            let known = UNFILLED
                .iter()
                .find(|known| **known == name || **known == full_name);
            if let Some(known) = known {
                unused.remove(known);
            } else {
                lost.insert(full_name);
            }
        }
    }
    assert!(lost.is_empty(), "fields lost on the way down: {lost:#?}");
    assert!(unused.is_empty(), "remove from UNFILLED: {unused:?}");
}

/// Entities a client lacks keep the fields every entity has, and nothing else.
#[test]
fn unknown_entities_keep_the_base_fields() {
    for (version, base) in [
        // Frozen ticks are new in 1.17
        (V::V_1_16_4, [0, 1, 2, 3, 4, 5, 6, u8::MAX]),
        (V::V_1_18, [0, 1, 2, 3, 4, 5, 6, 7]),
        (V::V_1_21_4, [0, 1, 2, 3, 4, 5, 6, 7]),
    ] {
        let fields = fields(tables_for(version).unwrap(), "happy_ghast").unwrap();
        assert_eq!(fields[..8], base, "{version:?}");
        assert!(fields[8..].iter().all(|&id| id == u8::MAX), "{version:?}");
    }
}

/// 1.7 has names only for mobs, where other entities keep their own fields.
#[test]
fn unknown_entities_keep_the_watched_base_fields() {
    for (version, base) in [
        (V::V_1_7_6, &[0, 1 << 5 | 1][..]),
        (V::V_1_8, &[0, 1 << 5 | 1, 4 << 5 | 2, 3, 4]),
    ] {
        let fields = watched(version, "happy_ghast").unwrap();
        let headers: Vec<_> = fields.iter().flatten().map(|field| field.header).collect();
        assert_eq!(headers, base, "{version:?}");
    }
}
