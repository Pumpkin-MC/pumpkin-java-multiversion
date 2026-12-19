//! Item component payloads whose layout differs between the client and core: tooltip display,
//! consumable and equippable.
//!
//! TODO: sounds and effects inside the effects of consumables keep the 26.4 ids.

use pumpkin_data::data_component::DataComponent;
use pumpkin_protocol::{
    IdOr, SoundEvent, VarInt,
    codec::data_component::deserialize,
    ser::{NetworkReadExt, NetworkReadSliceExt, NetworkWriteExt},
};
use pumpkin_util::version::JavaMinecraftVersion;

use crate::remap::{
    data_component_type_id_remap::{
        remap_data_component_type_id_for_version, remap_data_component_type_id_from_version,
    },
    entity_id_remap::{remap_entity_id_for_version, remap_entity_id_from_version},
    sound_id_remap::{remap_sound_id_for_version, remap_sound_id_from_version},
};

eras! {
    enum EquippableFormat {
        /// Slot, sound, asset, overlay, entities, three flags.
        V1_21_2 = V_1_21_2,
        /// `equip_on_interact`.
        V1_21_5 = V_1_21_5,
        /// `can_be_sheared` and the shearing sound.
        V1_21_6 = V_1_21_6,
    }
}

/// The silent sound older clients have where 26.4 has none.
const NO_SOUND: &str = "minecraft:intentionally_empty";

/// Whether `id`'s payload differs from 26.4's for `version`.
#[must_use]
pub fn differs(id: DataComponent, version: JavaMinecraftVersion) -> bool {
    matches!(
        id,
        DataComponent::TooltipDisplay | DataComponent::Consumable | DataComponent::Equippable
    ) && version < JavaMinecraftVersion::V_26_4
}

/// A remapped id, `None` when the other version has no counterpart: the tables give `0` then.
fn known(id: u16, mapped: u16) -> Option<u16> {
    (mapped != 0 || id == 0).then_some(mapped)
}

fn read_sound(read: &mut &[u8]) -> Option<IdOr<SoundEvent>> {
    IdOr::read(read, |read| {
        Ok(SoundEvent {
            sound_name: read.get_str()?.into(),
            range: read.get_option(NetworkReadExt::get_f32_be)?,
        })
    })
    .ok()
}

fn write_sound(sound: &IdOr<SoundEvent>, out: &mut Vec<u8>) -> Option<()> {
    sound
        .write(out, |out, sound| {
            out.write_string(&sound.sound_name)?;
            out.write_option(&sound.range, |out, range| out.write_f32_be(*range))
        })
        .ok()
}

fn silent() -> IdOr<SoundEvent> {
    IdOr::Value(SoundEvent {
        sound_name: NO_SOUND.into(),
        range: None,
    })
}

/// An optional 26.4 sound as an older client's required one, silent if the client lacks it.
fn sound_from_current(
    read: &mut &[u8],
    version: JavaMinecraftVersion,
    out: &mut Vec<u8>,
) -> Option<()> {
    let sound = if read.get_bool().ok()? {
        match read_sound(read)? {
            IdOr::Id(id) => known(id, remap_sound_id_for_version(id, version)).map(IdOr::Id),
            sound => Some(sound),
        }
    } else {
        None
    };
    write_sound(&sound.unwrap_or_else(silent), out)
}

/// An older client's required sound as an optional 26.4 one.
fn sound_to_current(
    read: &mut &[u8],
    version: JavaMinecraftVersion,
    out: &mut Vec<u8>,
) -> Option<()> {
    let sound = match read_sound(read)? {
        IdOr::Id(id) => IdOr::Id(known(id, remap_sound_id_from_version(id, version))?),
        IdOr::Value(sound) if sound.sound_name == NO_SOUND => return out.write_bool(false).ok(),
        sound => sound,
    };
    out.write_bool(true).ok()?;
    write_sound(&sound, out)
}

fn copy_var_int(read: &mut &[u8], out: &mut Vec<u8>) -> Option<i32> {
    let value = read.get_var_int().ok()?;
    out.write_var_int(&value).ok()?;
    Some(value.0)
}

fn copy_bool(read: &mut &[u8], out: &mut Vec<u8>) -> Option<bool> {
    let value = read.get_bool().ok()?;
    out.write_bool(value).ok()?;
    Some(value)
}

fn copy_optional_string(read: &mut &[u8], out: &mut Vec<u8>) -> Option<()> {
    if copy_bool(read, out)? {
        out.write_string(read.get_str_borrowed().ok()?).ok()?;
    }
    Some(())
}

/// An optional entity type holder set: a tag, or ids. `map` leaves one out with `Some(None)` and
/// fails the component with `None`.
fn copy_entity_types(
    read: &mut &[u8],
    out: &mut Vec<u8>,
    map: impl Fn(u16) -> Option<Option<u16>>,
) -> Option<()> {
    if !copy_bool(read, out)? {
        return Some(());
    }
    let len = read.get_var_int().ok()?.0;
    if len == 0 {
        out.write_var_int(&VarInt(0)).ok()?;
        return out.write_string(read.get_str_borrowed().ok()?).ok();
    }
    let mut ids = Vec::new();
    for _ in 1..len {
        let id = u16::try_from(read.get_var_int().ok()?.0).ok()?;
        ids.extend(map(id)?);
    }
    out.write_var_int(&VarInt(ids.len() as i32 + 1)).ok()?;
    for id in ids {
        out.write_var_int(&VarInt(i32::from(id))).ok()?;
    }
    Some(())
}

/// Copies the hidden components, mapping their ids with `map` and leaving out unknown ones.
fn copy_hidden(read: &mut &[u8], out: &mut Vec<u8>, map: impl Fn(u32) -> u32) -> Option<()> {
    let mut hidden = Vec::new();
    for _ in 0..read.get_var_int().ok()?.0 {
        let id = u32::try_from(read.get_var_int().ok()?.0).ok()?;
        let mapped = map(id);
        if mapped != 0 || id == 0 {
            hidden.push(VarInt(mapped as i32));
        }
    }
    out.write_var_int(&VarInt(hidden.len() as i32)).ok()?;
    for id in hidden {
        out.write_var_int(&id).ok()?;
    }
    Some(())
}

/// A 26.4 payload of a component [`differs`] reports in the client's layout. `None` when the
/// payload is unreadable.
pub fn from_current(
    id: DataComponent,
    mut read: &[u8],
    version: JavaMinecraftVersion,
    out: &mut Vec<u8>,
) -> Option<()> {
    let read = &mut read;
    match id {
        DataComponent::TooltipDisplay => {
            read.get_bool().ok()?; // split lines
            copy_bool(read, out)?;
            copy_hidden(read, out, |id| {
                remap_data_component_type_id_for_version(id, version)
            })?;
        }
        DataComponent::Consumable => {
            out.write_f32_be(read.get_f32_be().ok()?).ok()?;
            copy_var_int(read, out)?; // animation
            sound_from_current(read, version, out)?;
            out.extend_from_slice(read);
        }
        DataComponent::Equippable => {
            let format = EquippableFormat::of(version);
            copy_var_int(read, out)?; // slot
            sound_from_current(read, version, out)?;
            copy_optional_string(read, out)?; // asset
            copy_optional_string(read, out)?; // camera overlay
            copy_entity_types(read, out, |id| {
                Some(known(id, remap_entity_id_for_version(id, version)))
            })?;
            // dispensable, swappable, damage on hurt
            for _ in 0..3 {
                copy_bool(read, out)?;
            }
            let equip_on_interact = read.get_bool().ok()?;
            if format >= EquippableFormat::V1_21_5 {
                out.write_bool(equip_on_interact).ok()?;
            }
            let can_be_sheared = read.get_bool().ok()?;
            if format >= EquippableFormat::V1_21_6 {
                out.write_bool(can_be_sheared).ok()?;
                sound_from_current(read, version, out)?;
            }
        }
        _ => out.extend_from_slice(read),
    }
    Some(())
}

/// A client payload of a component [`differs`] reports in 26.4's layout, read off `read`.
pub fn to_current(
    id: DataComponent,
    read: &mut &[u8],
    version: JavaMinecraftVersion,
    out: &mut Vec<u8>,
) -> Option<()> {
    match id {
        DataComponent::TooltipDisplay => {
            out.write_bool(true).ok()?; // split lines, as before 26.4
            copy_bool(read, out)?;
            copy_hidden(read, out, |id| {
                remap_data_component_type_id_from_version(id, version)
            })?;
        }
        DataComponent::Consumable => {
            let mut payload = Vec::new();
            payload.write_f32_be(read.get_f32_be().ok()?).ok()?;
            copy_var_int(read, &mut payload)?; // animation
            sound_to_current(read, version, &mut payload)?;
            payload.extend_from_slice(read);
            // The effects end where core's decoder stops
            let mut rest = payload.as_slice();
            deserialize(id, &mut rest).ok()?;
            *read = &read[read.len().checked_sub(rest.len())?..];
            out.extend_from_slice(&payload[..payload.len() - rest.len()]);
        }
        DataComponent::Equippable => {
            let format = EquippableFormat::of(version);
            copy_var_int(read, out)?; // slot
            sound_to_current(read, version, out)?;
            copy_optional_string(read, out)?; // asset
            copy_optional_string(read, out)?; // camera overlay
            copy_entity_types(read, out, |id| {
                known(id, remap_entity_id_from_version(id, version)).map(Some)
            })?;
            for _ in 0..3 {
                copy_bool(read, out)?;
            }
            let equip_on_interact = format >= EquippableFormat::V1_21_5 && read.get_bool().ok()?;
            out.write_bool(equip_on_interact).ok()?;
            if format >= EquippableFormat::V1_21_6 {
                copy_bool(read, out)?;
                sound_to_current(read, version, out)?;
            } else {
                out.write_bool(false).ok()?; // can be sheared
                out.write_bool(false).ok()?; // shearing sound
            }
        }
        _ => return None,
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use pumpkin_data::data_component_impl::{
        EquipmentSlot, EquippableImpl, IDSet, TooltipDisplayImpl,
    };
    use pumpkin_data::{entity::EntityType, sound::Sound};
    use pumpkin_protocol::codec::data_component::serialize;

    use super::*;

    fn payload(
        id: DataComponent,
        data: &dyn pumpkin_data::data_component_impl::DataComponentImpl,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        serialize(id, data, &mut out).unwrap();
        out
    }

    #[test]
    fn tooltip_display_drops_split_lines_and_maps_hidden_ids() {
        let version = JavaMinecraftVersion::V_26_3;
        let current = payload(
            DataComponent::TooltipDisplay,
            &TooltipDisplayImpl {
                split_lines: true,
                hide_tooltip: false,
                hidden_components: Cow::Owned(vec![DataComponent::StoredEnchantments]),
            },
        );
        let mut client = Vec::new();
        from_current(
            DataComponent::TooltipDisplay,
            &current,
            version,
            &mut client,
        )
        .unwrap();
        // 26.4 added dispense behavior before stored enchantments
        assert_eq!(
            client,
            [0, 1, DataComponent::StoredEnchantments.to_id() - 1]
        );

        let mut back = Vec::new();
        to_current(
            DataComponent::TooltipDisplay,
            &mut client.as_slice(),
            version,
            &mut back,
        )
        .unwrap();
        assert_eq!(back, current);
    }

    /// A component to the client and back.
    fn round_trip(
        id: DataComponent,
        current: &[u8],
        version: JavaMinecraftVersion,
    ) -> (Vec<u8>, Option<Vec<u8>>) {
        let mut client = Vec::new();
        from_current(id, current, version, &mut client).unwrap();
        let mut read = client.as_slice();
        let mut back = Vec::new();
        let back = to_current(id, &mut read, version, &mut back).map(|()| back);
        assert!(back.is_none() || read.is_empty());
        (client, back)
    }

    fn equippable(sound: Option<Sound>, entities: &[&'static EntityType]) -> EquippableImpl {
        EquippableImpl {
            slot: &EquipmentSlot::HEAD,
            equip_sound: sound.map(pumpkin_data::data_component_impl::IdOr::Id),
            asset_id: Some(Cow::Borrowed("minecraft:iron")),
            camera_overlay: None,
            allowed_entities: Some(IDSet::IDs(entities.to_vec().into())),
            dispensable: true,
            swappable: false,
            damage_on_hurt: true,
            equip_on_interact: true,
            can_be_sheared: true,
            shearing_sound: None,
        }
    }

    /// Field order and presence as in the `Equippable` of the 1.21.2, 1.21.5, 1.21.6 and 26.3
    /// clients.
    #[test]
    fn equippable_has_the_clients_fields() {
        let current = payload(DataComponent::Equippable, &equippable(None, &[]));
        let mut silent = vec![0, NO_SOUND.len() as u8];
        silent.extend_from_slice(NO_SOUND.as_bytes());
        silent.push(0);

        for (version, flags, sheared) in [
            (JavaMinecraftVersion::V_1_21_2, &[1, 0, 1][..], false),
            (JavaMinecraftVersion::V_1_21_5, &[1, 0, 1, 1], false),
            (JavaMinecraftVersion::V_1_21_6, &[1, 0, 1, 1, 1], true),
            (JavaMinecraftVersion::V_26_3, &[1, 0, 1, 1, 1], true),
        ] {
            let (client, back) = round_trip(DataComponent::Equippable, &current, version);
            let mut expected = vec![current[0]];
            expected.extend_from_slice(&silent);
            expected.extend_from_slice(&[1, 14]);
            expected.extend_from_slice(b"minecraft:iron");
            // No overlay, an empty entity set
            expected.extend_from_slice(&[0, 1, 1]);
            expected.extend_from_slice(flags);
            if sheared {
                expected.extend_from_slice(&silent);
                assert_eq!(back.as_ref(), Some(&current), "{version:?}");
            }
            assert_eq!(client, expected, "{version:?}");
            // Whatever the client lacks still has to be a whole 26.4 component
            deserialize(DataComponent::Equippable, &mut back.unwrap().as_slice()).unwrap();
        }
    }

    #[test]
    fn equippable_ids_are_the_clients() {
        let version = JavaMinecraftVersion::V_26_3;
        let pig = &EntityType::PIG;
        let sound = Sound::BlockAnvilUse;
        let current = payload(DataComponent::Equippable, &equippable(Some(sound), &[pig]));
        let (client, back) = round_trip(DataComponent::Equippable, &current, version);
        assert_ne!(client, current);
        assert_eq!(back, Some(current));

        // Zombie and the new frostbite share an id, so the stack is dropped rather than changed
        let zombie = remap_entity_id_for_version(EntityType::ZOMBIE.id, version);
        assert_eq!(
            zombie,
            remap_entity_id_for_version(EntityType::FROSTBITE.id, version)
        );
        let current = payload(
            DataComponent::Equippable,
            &equippable(None, &[&EntityType::ZOMBIE]),
        );
        let (_, back) = round_trip(DataComponent::Equippable, &current, version);
        assert_eq!(back, None);
    }

    #[test]
    fn consumable_sound_is_required_before_26_4() {
        let version = JavaMinecraftVersion::V_1_21_2;
        // Seconds, animation, sound, particles, one effect: teleport randomly
        let effects = [1, 1, 3, 65, 0, 0, 0];
        let mut current = vec![63, 128, 0, 0, 1, 0];
        current.extend_from_slice(&effects);
        let (client, back) = round_trip(DataComponent::Consumable, &current, version);
        let mut read = &client[5..];
        assert!(
            matches!(read_sound(&mut read), Some(IdOr::Value(sound)) if sound.sound_name == NO_SOUND)
        );
        assert_eq!(read, effects);
        assert_eq!(back, Some(current.clone()));

        // What follows the component stays unread
        let mut more = client.clone();
        more.push(99);
        let mut read = more.as_slice();
        to_current(
            DataComponent::Consumable,
            &mut read,
            version,
            &mut Vec::new(),
        )
        .unwrap();
        assert_eq!(read, [99]);
    }
}
