//! Spawn eggs before 1.13: one item, with the entity in its damage or NBT.

use pumpkin_data::item::Item;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::version::JavaMinecraftVersion;

/// The id of every spawn egg.
pub const SPAWN_EGG: u16 = 383;

/// NBT key of the entity since 1.9.
const ENTITY: &str = "EntityTag";

eras! {
    enum EggFormat {
        /// Entity id as the damage.
        V1_7 = V_1_7_2,
        /// Entity name in the NBT.
        V1_9 = V_1_9,
        /// Today's kind of names.
        V1_11 = V_1_11,
        /// One item per entity.
        V1_13 = V_1_13,
    }
}

struct Egg {
    item: u16,
    /// The first version with the egg.
    since: JavaMinecraftVersion,
    /// The entity's name from 1.11 to 1.12.2.
    name: &'static str,
    /// The entity's id and name before 1.11, for the eggs from then.
    before_1_11: Option<(u16, &'static str)>,
}

const fn old(
    item: &Item,
    since: JavaMinecraftVersion,
    id: u16,
    old_name: &'static str,
    name: &'static str,
) -> Egg {
    Egg {
        item: item.id,
        since,
        name,
        before_1_11: Some((id, old_name)),
    }
}

const fn new(item: &Item, since: JavaMinecraftVersion, name: &'static str) -> Egg {
    Egg {
        item: item.id,
        since,
        name,
        before_1_11: None,
    }
}

const EGGS: &[Egg] = {
    use JavaMinecraftVersion as V;
    &[
        old(
            &Item::CREEPER_SPAWN_EGG,
            V::V_1_7_2,
            50,
            "Creeper",
            "minecraft:creeper",
        ),
        old(
            &Item::SKELETON_SPAWN_EGG,
            V::V_1_7_2,
            51,
            "Skeleton",
            "minecraft:skeleton",
        ),
        old(
            &Item::SPIDER_SPAWN_EGG,
            V::V_1_7_2,
            52,
            "Spider",
            "minecraft:spider",
        ),
        old(
            &Item::ZOMBIE_SPAWN_EGG,
            V::V_1_7_2,
            54,
            "Zombie",
            "minecraft:zombie",
        ),
        old(
            &Item::SLIME_SPAWN_EGG,
            V::V_1_7_2,
            55,
            "Slime",
            "minecraft:slime",
        ),
        old(
            &Item::GHAST_SPAWN_EGG,
            V::V_1_7_2,
            56,
            "Ghast",
            "minecraft:ghast",
        ),
        old(
            &Item::ZOMBIFIED_PIGLIN_SPAWN_EGG,
            V::V_1_7_2,
            57,
            "PigZombie",
            "minecraft:zombie_pigman",
        ),
        old(
            &Item::ENDERMAN_SPAWN_EGG,
            V::V_1_7_2,
            58,
            "Enderman",
            "minecraft:enderman",
        ),
        old(
            &Item::CAVE_SPIDER_SPAWN_EGG,
            V::V_1_7_2,
            59,
            "CaveSpider",
            "minecraft:cave_spider",
        ),
        old(
            &Item::SILVERFISH_SPAWN_EGG,
            V::V_1_7_2,
            60,
            "Silverfish",
            "minecraft:silverfish",
        ),
        old(
            &Item::BLAZE_SPAWN_EGG,
            V::V_1_7_2,
            61,
            "Blaze",
            "minecraft:blaze",
        ),
        old(
            &Item::MAGMA_CUBE_SPAWN_EGG,
            V::V_1_7_2,
            62,
            "LavaSlime",
            "minecraft:magma_cube",
        ),
        old(&Item::BAT_SPAWN_EGG, V::V_1_7_2, 65, "Bat", "minecraft:bat"),
        old(
            &Item::WITCH_SPAWN_EGG,
            V::V_1_7_2,
            66,
            "Witch",
            "minecraft:witch",
        ),
        old(
            &Item::ENDERMITE_SPAWN_EGG,
            V::V_1_8,
            67,
            "Endermite",
            "minecraft:endermite",
        ),
        old(
            &Item::GUARDIAN_SPAWN_EGG,
            V::V_1_8,
            68,
            "Guardian",
            "minecraft:guardian",
        ),
        old(
            &Item::SHULKER_SPAWN_EGG,
            V::V_1_9,
            69,
            "Shulker",
            "minecraft:shulker",
        ),
        old(&Item::PIG_SPAWN_EGG, V::V_1_7_2, 90, "Pig", "minecraft:pig"),
        old(
            &Item::SHEEP_SPAWN_EGG,
            V::V_1_7_2,
            91,
            "Sheep",
            "minecraft:sheep",
        ),
        old(&Item::COW_SPAWN_EGG, V::V_1_7_2, 92, "Cow", "minecraft:cow"),
        old(
            &Item::CHICKEN_SPAWN_EGG,
            V::V_1_7_2,
            93,
            "Chicken",
            "minecraft:chicken",
        ),
        old(
            &Item::SQUID_SPAWN_EGG,
            V::V_1_7_2,
            94,
            "Squid",
            "minecraft:squid",
        ),
        old(
            &Item::WOLF_SPAWN_EGG,
            V::V_1_7_2,
            95,
            "Wolf",
            "minecraft:wolf",
        ),
        old(
            &Item::MOOSHROOM_SPAWN_EGG,
            V::V_1_7_2,
            96,
            "MushroomCow",
            "minecraft:mooshroom",
        ),
        old(
            &Item::OCELOT_SPAWN_EGG,
            V::V_1_7_2,
            98,
            "Ozelot",
            "minecraft:ocelot",
        ),
        old(
            &Item::HORSE_SPAWN_EGG,
            V::V_1_7_2,
            100,
            "EntityHorse",
            "minecraft:horse",
        ),
        old(
            &Item::RABBIT_SPAWN_EGG,
            V::V_1_8,
            101,
            "Rabbit",
            "minecraft:rabbit",
        ),
        old(
            &Item::POLAR_BEAR_SPAWN_EGG,
            V::V_1_10,
            102,
            "PolarBear",
            "minecraft:polar_bear",
        ),
        old(
            &Item::VILLAGER_SPAWN_EGG,
            V::V_1_7_2,
            120,
            "Villager",
            "minecraft:villager",
        ),
        new(
            &Item::ELDER_GUARDIAN_SPAWN_EGG,
            V::V_1_11,
            "minecraft:elder_guardian",
        ),
        new(
            &Item::WITHER_SKELETON_SPAWN_EGG,
            V::V_1_11,
            "minecraft:wither_skeleton",
        ),
        new(&Item::STRAY_SPAWN_EGG, V::V_1_11, "minecraft:stray"),
        new(&Item::HUSK_SPAWN_EGG, V::V_1_11, "minecraft:husk"),
        new(
            &Item::ZOMBIE_VILLAGER_SPAWN_EGG,
            V::V_1_11,
            "minecraft:zombie_villager",
        ),
        new(
            &Item::SKELETON_HORSE_SPAWN_EGG,
            V::V_1_11,
            "minecraft:skeleton_horse",
        ),
        new(
            &Item::ZOMBIE_HORSE_SPAWN_EGG,
            V::V_1_11,
            "minecraft:zombie_horse",
        ),
        new(&Item::DONKEY_SPAWN_EGG, V::V_1_11, "minecraft:donkey"),
        new(&Item::MULE_SPAWN_EGG, V::V_1_11, "minecraft:mule"),
        new(
            &Item::EVOKER_SPAWN_EGG,
            V::V_1_11,
            "minecraft:evocation_illager",
        ),
        new(&Item::VEX_SPAWN_EGG, V::V_1_11, "minecraft:vex"),
        new(
            &Item::VINDICATOR_SPAWN_EGG,
            V::V_1_11,
            "minecraft:vindication_illager",
        ),
        new(&Item::LLAMA_SPAWN_EGG, V::V_1_11, "minecraft:llama"),
        new(&Item::PARROT_SPAWN_EGG, V::V_1_12, "minecraft:parrot"),
    ]
};

impl Egg {
    /// The entity's id and name in `version`.
    fn entity(&self, version: JavaMinecraftVersion) -> Option<(u16, &'static str)> {
        if version < self.since {
            return None;
        }
        match EggFormat::of(version) {
            EggFormat::V1_7 | EggFormat::V1_9 => self.before_1_11,
            EggFormat::V1_11 => Some((0, self.name)),
            EggFormat::V1_13 => None,
        }
    }
}

fn entity(item: u16, version: JavaMinecraftVersion) -> Option<(u16, &'static str)> {
    EGGS.iter()
        .find(|egg| egg.item == item)
        .and_then(|egg| egg.entity(version))
}

/// Whether the client, from before 1.13, has an egg for the entity of the 26.4 egg `item`.
pub fn client_has(item: u16, version: JavaMinecraftVersion) -> bool {
    entity(item, version).is_some()
}

/// The damage that tells `item` apart from other eggs, `0` for all others.
pub fn damage(item: u16, version: JavaMinecraftVersion) -> u16 {
    if EggFormat::of(version) != EggFormat::V1_7 {
        return 0;
    }
    entity(item, version).map_or(0, |(id, _)| id)
}

/// The NBT that tells `item` apart from other eggs.
pub fn nbt(item: u16, version: JavaMinecraftVersion) -> Option<NbtCompound> {
    if EggFormat::of(version) == EggFormat::V1_7 {
        return None;
    }
    let (_, name) = entity(item, version)?;
    let mut entity = NbtCompound::new();
    entity.put_string("id", name.to_owned());
    let mut nbt = NbtCompound::new();
    nbt.put_compound(ENTITY, entity);
    Some(nbt)
}

/// The 26.4 egg of a client's one, `None` for an entity without an egg.
pub fn to_current(
    damage: i16,
    nbt: Option<&NbtCompound>,
    version: JavaMinecraftVersion,
) -> Option<u16> {
    let by_damage = EggFormat::of(version) == EggFormat::V1_7;
    let name = nbt
        .and_then(|nbt| nbt.get_compound(ENTITY))
        .and_then(|entity| entity.get_string("id"));
    EGGS.iter()
        .find(|egg| {
            egg.entity(version).is_some_and(|(id, egg_name)| {
                if by_damage {
                    i32::from(id) == i32::from(damage)
                } else {
                    Some(egg_name) == name
                }
            })
        })
        .map(|egg| egg.item)
}

#[cfg(test)]
mod tests {
    use JavaMinecraftVersion as V;

    use super::*;

    #[test]
    fn eggs_survive_the_round_trip() {
        for &version in crate::legacy::KNOWN_VERSIONS {
            for egg in EGGS {
                if version >= V::V_1_13 || version < egg.since {
                    assert!(!client_has(egg.item, version), "{version}: {}", egg.name);
                    continue;
                }
                let damage = i16::try_from(damage(egg.item, version)).unwrap();
                let nbt = nbt(egg.item, version);
                assert_eq!(
                    to_current(damage, nbt.as_ref(), version),
                    Some(egg.item),
                    "{version}: {}",
                    egg.name
                );
            }
        }
    }

    #[test]
    fn eggs_follow_the_version() {
        let sheep = Item::SHEEP_SPAWN_EGG.id;
        assert_eq!(damage(sheep, V::V_1_8), 91);
        assert!(nbt(sheep, V::V_1_8).is_none());
        for (version, name) in [(V::V_1_9, "Sheep"), (V::V_1_12_2, "minecraft:sheep")] {
            assert_eq!(damage(sheep, version), 0);
            let nbt = nbt(sheep, version).unwrap();
            let entity = nbt.get_compound("EntityTag").unwrap();
            assert_eq!(entity.get_string("id"), Some(name));
        }
        assert_eq!(to_current(0, None, V::V_1_8), None);
        assert_eq!(to_current(91, None, V::V_1_12_2), None);
    }
}
