//! Entity spawning: ADD_ENTITY.

use crate::legacy::{LegacyPacket, LegacyWrite};
use pumpkin_data::entity::EntityType;
use pumpkin_protocol::{VarInt, java::client::play::CSpawnEntity};
use pumpkin_util::{math::position::BlockPos, version::JavaMinecraftVersion};

use crate::legacy::ids;
use crate::legacy::removed::{
    spawn_living_entity::CSpawnLivingEntity, spawn_painting::CSpawnPainting,
};
use crate::remap::{
    block_state_remap::remap_block_state_for_version, entity_id_remap::remap_entity_id_for_version,
    painting_variant_id_remap::remap_painting_variant_id_for_version,
};
use crate::translate::entity_data;

eras! {
    pub enum SpawnFormat {
        /// Object type ids; paintings and living mobs have their own spawn packets.
        V1_7 = V_1_7_2,
        /// Entity type ids.
        V1_14 = V_1_14,
        /// Every entity spawns with ADD_ENTITY.
        V1_19 = V_1_19,
    }
}

eras! {
    pub enum MobTypeIds {
        /// Legacy mob ids, variants share their base mob's id.
        V1_7 = V_1_7_2,
        /// Variants split into their own ids, the rest stay legacy.
        V1_11 = V_1_11,
        /// Entity type ids.
        V1_14 = V_1_14,
    }
}

/// ADD_ENTITY, as `(client packet id, payload)`: the client's spawn packet, entity type and
/// falling block state.
pub fn add_entity_from_current(
    raw_payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<(i32, Vec<u8>)> {
    let spawn_entity =
        CSpawnEntity::read_packet_data(raw_payload, &pumpkin_data::packet::CURRENT_MC_VERSION)
            .ok()?;
    let entity_type_id = spawn_entity.r#type.0 as u16;
    entity_data::track_spawn(spawn_entity.entity_id.0, entity_type_id);
    let format = SpawnFormat::of(version);

    if version < JavaMinecraftVersion::V_1_20_2 && entity_type_id == EntityType::PLAYER.id {
        let id = ids::clientbound::play::SPAWN_PLAYER.to_id(version);
        if id != -1 {
            use pumpkin_protocol::ser::NetworkWriteExt;
            let mut buf = Vec::new();
            buf.write_var_int(&spawn_entity.entity_id).ok()?;
            if version <= JavaMinecraftVersion::V_1_7_6 {
                buf.write_string(&spawn_entity.entity_uuid.hyphenated().to_string())
                    .ok()?;
                buf.write_string("Player").ok()?;
                if version == JavaMinecraftVersion::V_1_7_6 {
                    buf.write_var_int(&VarInt(0)).ok()?;
                }
                buf.write_i32_be((spawn_entity.position.x * 32.0).floor() as i32)
                    .ok()?;
                buf.write_i32_be((spawn_entity.position.y * 32.0).floor() as i32)
                    .ok()?;
                buf.write_i32_be((spawn_entity.position.z * 32.0).floor() as i32)
                    .ok()?;
                buf.write_u8(spawn_entity.yaw).ok()?;
                buf.write_u8(spawn_entity.pitch).ok()?;
                buf.write_i16_be(0).ok()?;
                buf.extend_from_slice(&[0, 0, 127]);
            } else if version == JavaMinecraftVersion::V_1_8 {
                buf.write_uuid(&spawn_entity.entity_uuid).ok()?;
                buf.write_i32_be((spawn_entity.position.x * 32.0).floor() as i32)
                    .ok()?;
                buf.write_i32_be((spawn_entity.position.y * 32.0).floor() as i32)
                    .ok()?;
                buf.write_i32_be((spawn_entity.position.z * 32.0).floor() as i32)
                    .ok()?;
                buf.write_u8(spawn_entity.yaw).ok()?;
                buf.write_u8(spawn_entity.pitch).ok()?;
                buf.write_i16_be(0).ok()?;
                buf.extend_from_slice(&[0, 0, 127]);
            } else {
                buf.write_uuid(&spawn_entity.entity_uuid).ok()?;
                buf.write_f64_be(spawn_entity.position.x).ok()?;
                buf.write_f64_be(spawn_entity.position.y).ok()?;
                buf.write_f64_be(spawn_entity.position.z).ok()?;
                buf.write_u8(spawn_entity.yaw).ok()?;
                buf.write_u8(spawn_entity.pitch).ok()?;
                if version < JavaMinecraftVersion::V_1_15 {
                    // Entity flags, as the client throws on an empty list
                    buf.extend_from_slice(&[0, 0, 0xFF]);
                }
            }
            return Some((id, buf));
        }
    }

    if version < JavaMinecraftVersion::V_1_21_5 && entity_type_id == EntityType::EXPERIENCE_ORB.id {
        let id = ids::clientbound::play::SPAWN_EXPERIENCE_ORB.to_id(version);
        if id != -1 {
            use pumpkin_protocol::ser::NetworkWriteExt;
            let mut buf = Vec::new();
            buf.write_var_int(&spawn_entity.entity_id).ok()?;
            if version < JavaMinecraftVersion::V_1_9 {
                buf.write_i32_be((spawn_entity.position.x * 32.0).floor() as i32)
                    .ok()?;
                buf.write_i32_be((spawn_entity.position.y * 32.0).floor() as i32)
                    .ok()?;
                buf.write_i32_be((spawn_entity.position.z * 32.0).floor() as i32)
                    .ok()?;
            } else {
                buf.write_f64_be(spawn_entity.position.x).ok()?;
                buf.write_f64_be(spawn_entity.position.y).ok()?;
                buf.write_f64_be(spawn_entity.position.z).ok()?;
            }
            buf.write_i16_be((spawn_entity.data.0.max(1)) as i16).ok()?;
            return Some((id, buf));
        }
    }

    if format < SpawnFormat::V1_19 && entity_type_id == EntityType::PAINTING.id {
        let painting = CSpawnPainting::new(
            spawn_entity.entity_id,
            spawn_entity.entity_uuid,
            String::new(),
            VarInt(
                remap_painting_variant_id_for_version(spawn_entity.data.0 as u32, version) as i32,
            ),
            BlockPos::new(
                spawn_entity.position.x.floor() as i32,
                spawn_entity.position.y.floor() as i32,
                spawn_entity.position.z.floor() as i32,
            ),
            spawn_entity.yaw,
        );
        let mut buf = Vec::new();
        if let Some(id) = CSpawnPainting::legacy_id(version)
            && painting.write_legacy(&mut buf, &version).is_ok()
        {
            return Some((id, buf));
        }
    }

    if format < SpawnFormat::V1_19 && EntityType::from_raw(entity_type_id).is_some_and(|e| e.mob) {
        let living = CSpawnLivingEntity::new(
            spawn_entity.entity_id,
            spawn_entity.entity_uuid,
            VarInt(i32::from(remap_living_mob_type_for_version(
                entity_type_id,
                version,
            ))),
            spawn_entity.position,
            spawn_entity.pitch_degrees(),
            spawn_entity.yaw_degrees(),
            spawn_entity.head_yaw_degrees(),
            spawn_entity.velocity.0,
            None,
        );
        let mut buf = Vec::new();
        if let Some(id) = CSpawnLivingEntity::legacy_id(version)
            && living.write_legacy(&mut buf, &version).is_ok()
        {
            return Some((id, buf));
        }
    }

    if format == SpawnFormat::V1_7 {
        let object = object_from_current(spawn_entity, version)?;
        let mut buf = Vec::new();
        object.write_legacy(&mut buf, &version).ok()?;
        return Some((ids::clientbound::play::ADD_ENTITY.to_id(version), buf));
    }

    let remapped_type = VarInt(i32::from(remap_entity_id_for_version(
        entity_type_id,
        version,
    )));
    let remapped_data = if entity_type_id == EntityType::FALLING_BLOCK.id {
        u16::try_from(spawn_entity.data.0).map_or(spawn_entity.data, |state_id| {
            VarInt(i32::from(remap_block_state_for_version(state_id, version)))
        })
    } else {
        spawn_entity.data
    };

    let modified_spawn = CSpawnEntity {
        r#type: remapped_type,
        data: remapped_data,
        ..spawn_entity
    };
    let mut buf = Vec::new();
    modified_spawn.write_legacy(&mut buf, &version).ok()?;
    Some((ids::clientbound::play::ADD_ENTITY.to_id(version), buf))
}

/// An entity as the object of the pre-1.14 spawn packet, `None` if the client has no object for
/// it.
fn object_from_current(
    mut spawn: CSpawnEntity,
    version: JavaMinecraftVersion,
) -> Option<CSpawnEntity> {
    use JavaMinecraftVersion as V;

    let name = EntityType::from_raw(u16::try_from(spawn.r#type.0).ok()?)?.resource_name;
    let data = spawn.data.0;
    // Clients set the velocity only for a data above 0, and up to 1.8 it is not even sent otherwise
    let (object, since, data) = match name {
        _ if name.ends_with("_boat") || name.ends_with("_raft") => (1, V::V_1_7_2, 1),
        "item" => (2, V::V_1_7_2, 1),
        "area_effect_cloud" => (3, V::V_1_9, 1),
        "minecart" => (10, V::V_1_7_2, 0),
        "chest_minecart" => (10, V::V_1_7_2, 1),
        "furnace_minecart" => (10, V::V_1_7_2, 2),
        "tnt_minecart" => (10, V::V_1_7_2, 3),
        "spawner_minecart" => (10, V::V_1_7_2, 4),
        "hopper_minecart" => (10, V::V_1_7_2, 5),
        "command_block_minecart" => (10, V::V_1_7_2, 6),
        "tnt" => (50, V::V_1_7_2, 1),
        "end_crystal" => (51, V::V_1_7_2, 1),
        "spectral_arrow" if version >= V::V_1_9 => (91, V::V_1_9, arrow_owner(&spawn, version)),
        "trident" if version >= V::V_1_13 => (94, V::V_1_13, arrow_owner(&spawn, version)),
        "arrow" | "spectral_arrow" | "trident" => (60, V::V_1_7_2, arrow_owner(&spawn, version)),
        "snowball" | "ice_ball" => (61, V::V_1_7_2, 1),
        "egg" => (62, V::V_1_7_2, 1),
        "dragon_fireball" if version >= V::V_1_9 => (93, V::V_1_9, 1),
        "fireball" | "dragon_fireball" => (63, V::V_1_7_2, 1),
        "small_fireball" => (64, V::V_1_7_2, 1),
        "ender_pearl" => (65, V::V_1_7_2, 1),
        "wither_skull" => (66, V::V_1_7_2, 1),
        "shulker_bullet" => (67, V::V_1_9, 1),
        // Via's replacement for wind charges
        "llama_spit" | "wind_charge" | "breeze_wind_charge" => (68, V::V_1_11, 1),
        "falling_block" => (70, V::V_1_7_2, falling_block_data(data, version)),
        "item_frame" | "glow_item_frame" => (71, V::V_1_7_2, item_frame_data(&mut spawn, version)?),
        "eye_of_ender" => (72, V::V_1_7_2, 1),
        // TODO: the potion is the data before 1.9, but core only sends it as metadata
        "splash_potion" | "lingering_potion" => (73, V::V_1_7_2, 0),
        "experience_bottle" => (75, V::V_1_7_2, 1),
        "firework_rocket" => (76, V::V_1_7_2, 1),
        "leash_knot" => {
            block_aligned(&mut spawn, version);
            (77, V::V_1_7_2, 0)
        }
        "armor_stand" => (78, V::V_1_8, 1),
        "evoker_fangs" => (79, V::V_1_11, 1),
        // The player it belongs to
        "fishing_bobber" => (90, V::V_1_7_2, data),
        _ => return None,
    };
    if version < since {
        return None;
    }
    spawn.r#type = VarInt(object);
    spawn.data = VarInt(data);
    Some(spawn)
}

/// The shooter, one higher since 1.9. An arrow without one names itself, as vanilla did.
fn arrow_owner(spawn: &CSpawnEntity, version: JavaMinecraftVersion) -> i32 {
    let owner = if spawn.data.0 == 0 {
        spawn.entity_id.0
    } else {
        spawn.data.0
    };
    owner + i32::from(version >= JavaMinecraftVersion::V_1_9)
}

/// The block state: a state id in 1.13, block id and metadata before.
fn falling_block_data(state_id: i32, version: JavaMinecraftVersion) -> i32 {
    let state = u16::try_from(state_id).map_or(0, |id| remap_block_state_for_version(id, version));
    let state = i32::from(state);
    if version >= JavaMinecraftVersion::V_1_13 {
        return state;
    }
    let (block, metadata) = (state >> 4, state & 0xF);
    let shift = if version >= JavaMinecraftVersion::V_1_8 {
        12
    } else {
        16
    };
    block | metadata << shift
}

/// The side an item frame faces: the 26.4 index in 1.13, the horizontal one before, when there
/// were no frames on floors and ceilings. 1.7 wants the position of the block behind the frame.
fn item_frame_data(spawn: &mut CSpawnEntity, version: JavaMinecraftVersion) -> Option<i32> {
    let side = spawn.data.0;
    if version >= JavaMinecraftVersion::V_1_13 {
        return Some(side);
    }
    let (horizontal, behind_x, behind_z) = match side {
        2 => (2, 0.0, 1.0),  // north
        3 => (0, 0.0, -1.0), // south
        4 => (1, 1.0, 0.0),  // west
        5 => (3, -1.0, 0.0), // east
        _ => return None,
    };
    block_aligned(spawn, version);
    if version < JavaMinecraftVersion::V_1_8 {
        spawn.position.x += behind_x;
        spawn.position.z += behind_z;
    }
    Some(horizontal)
}

/// 1.7 cuts the position off towards 0 to get the block, which is off by one below 0.
fn block_aligned(spawn: &mut CSpawnEntity, version: JavaMinecraftVersion) {
    if version < JavaMinecraftVersion::V_1_8 {
        let position = &mut spawn.position;
        position.x = position.x.floor();
        position.y = position.y.floor();
        position.z = position.z.floor();
    }
}

/// Mob type ids of the separate living spawn packet.
#[must_use]
#[expect(clippy::too_many_lines)]
pub fn remap_living_mob_type_for_version(entity_id: u16, version: JavaMinecraftVersion) -> u16 {
    let ids = MobTypeIds::of(version);
    if ids == MobTypeIds::V1_14 {
        return remap_entity_id_for_version(entity_id, version);
    }

    if ids == MobTypeIds::V1_11 {
        if entity_id == EntityType::ELDER_GUARDIAN.id {
            return 4;
        } else if entity_id == EntityType::WITHER_SKELETON.id {
            return 5;
        } else if entity_id == EntityType::STRAY.id {
            return 6;
        } else if entity_id == EntityType::HUSK.id {
            return 23;
        } else if entity_id == EntityType::ZOMBIE_VILLAGER.id {
            return 27;
        } else if entity_id == EntityType::SKELETON_HORSE.id {
            return 28;
        } else if entity_id == EntityType::ZOMBIE_HORSE.id {
            return 29;
        } else if entity_id == EntityType::DONKEY.id {
            return 31;
        } else if entity_id == EntityType::MULE.id {
            return 32;
        } else if entity_id == EntityType::EVOKER.id {
            return 34;
        } else if entity_id == EntityType::VEX.id {
            return 35;
        } else if entity_id == EntityType::VINDICATOR.id {
            return 36;
        } else if entity_id == EntityType::ILLUSIONER.id {
            return 37;
        } else if entity_id == EntityType::LLAMA.id || entity_id == EntityType::TRADER_LLAMA.id {
            return 103;
        } else if entity_id == EntityType::PARROT.id {
            return 105;
        }
    }

    // 1.7.10 - 1.10 (and shared legacy base IDs for 1.11 - 1.12)
    if entity_id == EntityType::CREEPER.id {
        50
    } else if entity_id == EntityType::SKELETON.id
        || entity_id == EntityType::WITHER_SKELETON.id
        || entity_id == EntityType::STRAY.id
        || entity_id == EntityType::BOGGED.id
        || entity_id == EntityType::PARCHED.id
    {
        51
    } else if entity_id == EntityType::SPIDER.id {
        52
    } else if entity_id == EntityType::GIANT.id {
        53
    } else if entity_id == EntityType::ZOMBIE.id
        || entity_id == EntityType::DROWNED.id
        || entity_id == EntityType::HUSK.id
        || entity_id == EntityType::ZOMBIE_VILLAGER.id
    {
        54
    } else if entity_id == EntityType::SLIME.id {
        55
    } else if entity_id == EntityType::GHAST.id || entity_id == EntityType::HAPPY_GHAST.id {
        56
    } else if entity_id == EntityType::ZOMBIFIED_PIGLIN.id
        || entity_id == EntityType::PIGLIN.id
        || entity_id == EntityType::PIGLIN_BRUTE.id
    {
        57
    } else if entity_id == EntityType::ENDERMAN.id || entity_id == EntityType::CREAKING.id {
        58
    } else if entity_id == EntityType::CAVE_SPIDER.id {
        59
    } else if entity_id == EntityType::SILVERFISH.id {
        60
    } else if entity_id == EntityType::BLAZE.id || entity_id == EntityType::BREEZE.id {
        61
    } else if entity_id == EntityType::MAGMA_CUBE.id {
        62
    } else if entity_id == EntityType::ENDER_DRAGON.id {
        63
    } else if entity_id == EntityType::WITHER.id {
        64
    } else if entity_id == EntityType::BAT.id
        || entity_id == EntityType::VEX.id
        || entity_id == EntityType::ALLAY.id
        || entity_id == EntityType::BEE.id
        || entity_id == EntityType::PARROT.id
    {
        65
    } else if entity_id == EntityType::WITCH.id {
        66
    } else if entity_id == EntityType::ENDERMITE.id {
        67
    } else if entity_id == EntityType::GUARDIAN.id || entity_id == EntityType::ELDER_GUARDIAN.id {
        68
    } else if entity_id == EntityType::SHULKER.id {
        69
    } else if entity_id == EntityType::PIG.id
        || entity_id == EntityType::HOGLIN.id
        || entity_id == EntityType::ZOGLIN.id
        || entity_id == EntityType::STRIDER.id
    {
        90
    } else if entity_id == EntityType::SHEEP.id
        || entity_id == EntityType::GOAT.id
        || entity_id == EntityType::SNIFFER.id
        || entity_id == EntityType::ARMADILLO.id
    {
        91
    } else if entity_id == EntityType::COW.id || entity_id == EntityType::PANDA.id {
        92
    } else if entity_id == EntityType::CHICKEN.id {
        93
    } else if entity_id == EntityType::SQUID.id
        || entity_id == EntityType::GLOW_SQUID.id
        || entity_id == EntityType::DOLPHIN.id
        || entity_id == EntityType::COD.id
        || entity_id == EntityType::SALMON.id
        || entity_id == EntityType::PUFFERFISH.id
        || entity_id == EntityType::TROPICAL_FISH.id
        || entity_id == EntityType::TADPOLE.id
        || entity_id == EntityType::AXOLOTL.id
        || entity_id == EntityType::FROG.id
        || entity_id == EntityType::NAUTILUS.id
    {
        94
    } else if entity_id == EntityType::WOLF.id || entity_id == EntityType::FOX.id {
        95
    } else if entity_id == EntityType::MOOSHROOM.id {
        96
    } else if entity_id == EntityType::SNOW_GOLEM.id {
        97
    } else if entity_id == EntityType::OCELOT.id || entity_id == EntityType::CAT.id {
        98
    } else if entity_id == EntityType::IRON_GOLEM.id
        || entity_id == EntityType::COPPER_GOLEM.id
        || entity_id == EntityType::RAVAGER.id
        || entity_id == EntityType::WARDEN.id
    {
        99
    } else if entity_id == EntityType::HORSE.id
        || entity_id == EntityType::DONKEY.id
        || entity_id == EntityType::MULE.id
        || entity_id == EntityType::ZOMBIE_HORSE.id
        || entity_id == EntityType::SKELETON_HORSE.id
        || entity_id == EntityType::CAMEL.id
        || entity_id == EntityType::LLAMA.id
        || entity_id == EntityType::TRADER_LLAMA.id
    {
        100
    } else if entity_id == EntityType::RABBIT.id {
        if version <= JavaMinecraftVersion::V_1_7_6 {
            93 // Chicken fallback in 1.7.10
        } else {
            101
        }
    } else if entity_id == EntityType::POLAR_BEAR.id {
        if version < JavaMinecraftVersion::V_1_10 {
            92 // Cow fallback in < 1.10
        } else {
            102
        }
    } else if entity_id == EntityType::VILLAGER.id
        || entity_id == EntityType::WANDERING_TRADER.id
        || entity_id == EntityType::PILLAGER.id
        || entity_id == EntityType::VINDICATOR.id
        || entity_id == EntityType::EVOKER.id
        || entity_id == EntityType::ILLUSIONER.id
    {
        120
    } else {
        54
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use pumpkin_protocol::{ClientPacket, ser::NetworkReadExt};
    use pumpkin_util::math::vector3::Vector3;

    /// Type, position and data of `entity` spawned for a client before 1.14, and whether a
    /// velocity follows.
    fn object(
        entity: &EntityType,
        data: i32,
        version: JavaMinecraftVersion,
    ) -> Option<(u8, [f64; 3], i32, bool)> {
        let mut current = Vec::new();
        CSpawnEntity::new(
            VarInt(40),
            uuid::Uuid::nil(),
            VarInt(i32::from(entity.id)),
            Vector3::new(1.5, 64.5, -2.5),
            0.0,
            0.0,
            0.0,
            VarInt(data),
            Vector3::new(0.5, 0.0, 0.0),
        )
        .write_packet_data(&mut current, &pumpkin_data::packet::CURRENT_MC_VERSION)
        .unwrap();
        let (id, payload) = add_entity_from_current(&current, version)?;
        assert_eq!(id, ids::clientbound::play::ADD_ENTITY.to_id(version));

        let v1_9 = version >= JavaMinecraftVersion::V_1_9;
        let mut read = payload.as_slice();
        assert_eq!(read.get_var_int().unwrap().0, 40);
        if v1_9 {
            read.get_uuid().unwrap();
        }
        let object = read.get_u8().unwrap();
        let position = std::array::from_fn(|_| {
            if v1_9 {
                read.get_f64_be().unwrap()
            } else {
                f64::from(read.get_i32_be().unwrap()) / 32.0
            }
        });
        read.get_u8().unwrap();
        read.get_u8().unwrap();
        let data = read.get_i32_be().unwrap();
        let velocity = !read.is_empty();
        if velocity {
            assert_eq!(read.get_i16_be().unwrap(), 4000);
        }
        Some((object, position, data, velocity))
    }

    fn type_and_data(
        entity: &EntityType,
        data: i32,
        version: JavaMinecraftVersion,
    ) -> Option<(u8, i32)> {
        object(entity, data, version).map(|(object, _, data, _)| (object, data))
    }

    /// Types as in the spawn handlers of the 1.7.10, 1.8.9, 1.9, 1.12.2 and 1.13 clients.
    #[test]
    fn objects_before_1_14_get_their_type() {
        use JavaMinecraftVersion as V;

        for (entity, version, expected) in [
            (&EntityType::OAK_BOAT, V::V_1_12_2, Some((1, 1))),
            (&EntityType::BAMBOO_CHEST_RAFT, V::V_1_7_6, Some((1, 1))),
            (&EntityType::ITEM, V::V_1_8, Some((2, 1))),
            (&EntityType::MINECART, V::V_1_12_2, Some((10, 0))),
            (&EntityType::HOPPER_MINECART, V::V_1_12_2, Some((10, 5))),
            (&EntityType::SHULKER_BULLET, V::V_1_12_2, Some((67, 1))),
            (&EntityType::TRIDENT, V::V_1_13, Some((94, 41))),
            (&EntityType::TRIDENT, V::V_1_12_2, Some((60, 41))),
            (&EntityType::SPECTRAL_ARROW, V::V_1_9, Some((91, 41))),
            (&EntityType::SPECTRAL_ARROW, V::V_1_8, Some((60, 40))),
            (&EntityType::ICE_BALL, V::V_1_12_2, Some((61, 1))),
            (&EntityType::WIND_CHARGE, V::V_1_11, Some((68, 1))),
            (&EntityType::WIND_CHARGE, V::V_1_10, None),
            (&EntityType::ARMOR_STAND, V::V_1_8, Some((78, 1))),
            (&EntityType::ARMOR_STAND, V::V_1_7_6, None),
            (&EntityType::TEXT_DISPLAY, V::V_1_12_2, None),
        ] {
            let name = entity.resource_name;
            assert_eq!(type_and_data(entity, 0, version), expected, "{name}");
        }
    }

    #[test]
    fn projectiles_before_1_9_carry_their_velocity() {
        for entity in [
            &EntityType::ARROW,
            &EntityType::SNOWBALL,
            &EntityType::FIREBALL,
        ] {
            let (.., velocity) = object(entity, 0, JavaMinecraftVersion::V_1_8).unwrap();
            assert!(velocity, "{}", entity.resource_name);
        }
    }

    #[test]
    fn arrows_name_their_shooter() {
        let arrow = |version| type_and_data(&EntityType::ARROW, 7, version).unwrap().1;
        assert_eq!(arrow(JavaMinecraftVersion::V_1_8), 7);
        assert_eq!(arrow(JavaMinecraftVersion::V_1_9), 8);
        assert_eq!(arrow(JavaMinecraftVersion::V_1_13), 8);
    }

    #[test]
    fn falling_blocks_are_id_and_metadata_before_1_13() {
        let state = i32::from(pumpkin_data::Block::RED_SAND.default_state.id.as_u16());
        let falling = |version| {
            type_and_data(&EntityType::FALLING_BLOCK, state, version)
                .unwrap()
                .1
        };
        // Red sand is sand, id 12, with metadata 1
        assert_eq!(falling(JavaMinecraftVersion::V_1_7_6), 12 | 1 << 16);
        assert_eq!(falling(JavaMinecraftVersion::V_1_8), 12 | 1 << 12);
        assert_eq!(falling(JavaMinecraftVersion::V_1_12_2), 12 | 1 << 12);
        assert_eq!(falling(JavaMinecraftVersion::V_1_13), 67);
    }

    #[test]
    fn item_frames_keep_their_side() {
        let frame = |side, version| {
            object(&EntityType::ITEM_FRAME, side, version)
                .map(|(_, position, data, _)| (position, data))
        };
        let same = [1.5, 64.5, -2.5];
        for (side, horizontal, behind) in [
            (2, 2, [1.0, 64.0, -2.0]),
            (3, 0, [1.0, 64.0, -4.0]),
            (4, 1, [2.0, 64.0, -3.0]),
            (5, 3, [0.0, 64.0, -3.0]),
        ] {
            assert_eq!(
                frame(side, JavaMinecraftVersion::V_1_13),
                Some((same, side))
            );
            for version in [JavaMinecraftVersion::V_1_8, JavaMinecraftVersion::V_1_12_2] {
                assert_eq!(frame(side, version), Some((same, horizontal)));
            }
            assert_eq!(
                frame(side, JavaMinecraftVersion::V_1_7_6),
                Some((behind, horizontal))
            );
        }
        // On the floor
        assert!(frame(1, JavaMinecraftVersion::V_1_13).is_some());
        assert_eq!(frame(1, JavaMinecraftVersion::V_1_12_2), None);
    }

    #[test]
    fn standing_mob_gets_the_client_type() {
        let version = JavaMinecraftVersion::V_1_21_11;
        let spawn = |r#type: u16| {
            CSpawnEntity::new(
                VarInt(40),
                uuid::Uuid::nil(),
                VarInt(i32::from(r#type)),
                pumpkin_util::math::vector3::Vector3::new(1.0, 64.0, -3.0),
                10.0,
                90.0,
                90.0,
                VarInt(0),
                pumpkin_util::math::vector3::Vector3::new(0.0, 0.0, 0.0),
            )
        };
        let mut current = Vec::new();
        spawn(EntityType::WARDEN.id)
            .write_packet_data(&mut current, &pumpkin_data::packet::CURRENT_MC_VERSION)
            .unwrap();
        let client_type = remap_entity_id_for_version(EntityType::WARDEN.id, version);
        let mut expected = Vec::new();
        spawn(client_type)
            .write_legacy(&mut expected, &version)
            .unwrap();
        assert_eq!(
            add_entity_from_current(&current, version),
            Some((ids::clientbound::play::ADD_ENTITY.to_id(version), expected))
        );
    }
}
