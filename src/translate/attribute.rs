//! Entity attributes: UPDATE_ATTRIBUTES.

use pumpkin_data::{attributes::Attributes, entity::EntityType};
use pumpkin_protocol::{ServerPacket, VarInt, java::client::play::CUpdateAttributes};
use pumpkin_util::version::JavaMinecraftVersion;

use crate::remap::attribute_id_remap::remap_attribute_id_for_version;
use crate::translate::entity_data::entity_type;

eras! {
    pub enum AttributeFormat {
        /// Attributes by name, which core writes from the 26.4 id.
        Names = V_1_7_2,
        /// Names the client does not know are ignored.
        V1_16 = V_1_16,
        /// Attributes by registry id.
        Ids = V_1_20_5,
    }
}

/// Whether an entity before 1.16 has the attribute. Those clients throw on any other one, which
/// loses the rest of the packet. `entity` is `None` for the player itself, which never spawns.
fn older_entity_has(
    id: VarInt,
    entity: Option<&EntityType>,
    version: JavaMinecraftVersion,
) -> bool {
    use JavaMinecraftVersion as V;

    let is = |attribute: Attributes| id.0 == i32::from(attribute.id);
    let is_player = entity.is_none_or(|entity| entity.id == EntityType::PLAYER.id);
    if is(Attributes::MAX_HEALTH)
        || is(Attributes::KNOCKBACK_RESISTANCE)
        || is(Attributes::MOVEMENT_SPEED)
    {
        true
    } else if is(Attributes::ARMOR) {
        version >= V::V_1_9
    } else if is(Attributes::ARMOR_TOUGHNESS) {
        version >= V::V_1_9_3
    } else if is(Attributes::ATTACK_DAMAGE) {
        is_player
    } else if is(Attributes::ATTACK_SPEED) || is(Attributes::LUCK) {
        version >= V::V_1_9 && is_player
    } else if is(Attributes::JUMP_STRENGTH) {
        entity.is_some_and(|entity| {
            matches!(
                entity.resource_name,
                "horse" | "donkey" | "mule" | "skeleton_horse" | "zombie_horse"
            )
        })
    } else {
        false
    }
}

/// The client's attribute id, `None` when the client lacks the attribute.
fn client_attribute(
    id: VarInt,
    entity: Option<&EntityType>,
    version: JavaMinecraftVersion,
) -> Option<VarInt> {
    match AttributeFormat::of(version) {
        AttributeFormat::Names => return older_entity_has(id, entity, version).then_some(id),
        AttributeFormat::V1_16 => return Some(id),
        AttributeFormat::Ids => {}
    }
    let mapped = remap_attribute_id_for_version(id.0 as u32, version);
    // Missing attributes map to 0, which is also armor
    (mapped != 0 || id.0 == i32::from(Attributes::ARMOR.id)).then_some(VarInt(mapped as i32))
}

/// UPDATE_ATTRIBUTES: the client's attribute ids, dropping attributes it lacks.
pub fn update_attributes_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let mut packet =
        CUpdateAttributes::read(&mut payload, &pumpkin_data::packet::CURRENT_MC_VERSION).ok()?;
    let entity = entity_type(packet.entity_id.0).and_then(EntityType::from_raw);
    packet.properties.retain_mut(|property| {
        client_attribute(property.id, entity, version).is_some_and(|id| {
            property.id = id;
            true
        })
    });
    super::legacy_bytes(&packet, version)
}

#[cfg(test)]
mod tests {
    use crate::legacy::LegacyWrite;
    use pumpkin_protocol::ClientPacket;
    use pumpkin_protocol::java::client::play::Property;

    use super::*;

    /// Clients before 1.16 throw on attributes the entity does not have.
    #[test]
    fn older_clients_only_get_attributes_of_the_entity() {
        use JavaMinecraftVersion as V;

        let kept = |entity, version| -> Vec<&str> {
            Attributes::ALL
                .iter()
                .filter(|attribute| {
                    client_attribute(VarInt(i32::from(attribute.id)), entity, version).is_some()
                })
                .map(|attribute| attribute.name.trim_start_matches("minecraft:"))
                .collect()
        };
        let common = ["knockback_resistance", "max_health", "movement_speed"];
        assert_eq!(kept(Some(&EntityType::COW), V::V_1_8), common);
        for attribute in ["armor", "attack_speed", "luck"] {
            assert!(kept(None, V::V_1_9).contains(&attribute));
            assert!(!kept(None, V::V_1_8).contains(&attribute));
        }
        assert!(!kept(None, V::V_1_15).contains(&"jump_strength"));
        assert!(kept(Some(&EntityType::HORSE), V::V_1_15).contains(&"jump_strength"));
    }

    #[test]
    fn attributes_get_client_ids() {
        let packet = CUpdateAttributes::new(
            VarInt(1),
            vec![
                Property::new(
                    VarInt(i32::from(Attributes::SAFE_FALL_DISTANCE.id)),
                    3.0,
                    vec![],
                ),
                Property::new(
                    VarInt(i32::from(Attributes::FRICTION_MODIFIER.id)),
                    1.0,
                    vec![],
                ),
                Property::new(VarInt(i32::from(Attributes::ARMOR.id)), 2.0, vec![]),
            ],
        );
        let mut current = Vec::new();
        packet
            .write_packet_data(&mut current, &pumpkin_data::packet::CURRENT_MC_VERSION)
            .unwrap();

        let version = JavaMinecraftVersion::V_1_21_11;
        // 1.21.11 has no friction modifier
        let expected = CUpdateAttributes::new(
            VarInt(1),
            vec![
                Property::new(VarInt(24), 3.0, vec![]),
                Property::new(VarInt(0), 2.0, vec![]),
            ],
        );
        let mut expected_bytes = Vec::new();
        expected
            .write_legacy(&mut expected_bytes, &version)
            .unwrap();
        assert_eq!(
            update_attributes_from_current(&current, version),
            Some(expected_bytes)
        );
    }
}
