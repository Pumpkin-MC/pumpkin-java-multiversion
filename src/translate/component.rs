//! Item component payloads whose layout differs between the client and core: tooltip display,
//! consumable and equippable.

use pumpkin_data::data_component::DataComponent;
use pumpkin_protocol::{
    VarInt,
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
    pub enum TooltipDisplayFormat {
        /// Hide flag and hidden components.
        V1_21_5 = V_1_21_5,
        /// `split_lines` first.
        V26_4 = V_26_4,
    }
}

eras! {
    pub enum EquippableFormat {
        /// Slot, sound, asset, overlay, entities, three flags.
        V1_21_2 = V_1_21_2,
        /// `equip_on_interact`.
        V1_21_5 = V_1_21_5,
        /// `can_be_sheared` and the shearing sound.
        V1_21_6 = V_1_21_6,
        /// Both sounds optional.
        V26_4 = V_26_4,
    }
}

/// What older clients play where 26.4 plays nothing.
const NO_SOUND: &str = "minecraft:intentionally_empty";

/// Whether `id`'s payload differs from 26.4's for `version`.
#[must_use]
pub fn differs(id: DataComponent, version: JavaMinecraftVersion) -> bool {
    matches!(
        id,
        DataComponent::TooltipDisplay | DataComponent::Consumable | DataComponent::Equippable
    ) && version < JavaMinecraftVersion::V_26_4
}

/// Copies a sound holder, mapping a registry id with `map`.
fn copy_sound(read: &mut &[u8], out: &mut Vec<u8>, map: impl Fn(u16) -> u16) -> Option<()> {
    let holder = read.get_var_int().ok()?.0;
    if holder == 0 {
        out.write_var_int(&VarInt(0)).ok()?;
        out.write_string(read.get_str_borrowed().ok()?).ok()?;
        let range = read.get_option(NetworkReadExt::get_f32_be).ok()?;
        out.write_option(&range, |out, range| out.write_f32_be(*range))
            .ok()?;
    } else {
        let id = map(u16::try_from(holder - 1).ok()?);
        out.write_var_int(&VarInt(i32::from(id) + 1)).ok()?;
    }
    Some(())
}

/// An optional 26.4 sound as an older client's required one.
fn sound_from_current(
    read: &mut &[u8],
    version: JavaMinecraftVersion,
    out: &mut Vec<u8>,
) -> Option<()> {
    if read.get_bool().ok()? {
        copy_sound(read, out, |id| remap_sound_id_for_version(id, version))
    } else {
        out.write_var_int(&VarInt(0)).ok()?;
        out.write_string(NO_SOUND).ok()?;
        out.write_bool(false).ok()
    }
}

/// An older client's required sound as an optional 26.4 one.
fn sound_to_current(
    read: &mut &[u8],
    version: JavaMinecraftVersion,
    out: &mut Vec<u8>,
) -> Option<()> {
    out.write_bool(true).ok()?;
    copy_sound(read, out, |id| remap_sound_id_from_version(id, version))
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

/// An optional entity type holder set: a tag, or ids mapped with `map`.
fn copy_entity_types(read: &mut &[u8], out: &mut Vec<u8>, map: impl Fn(u16) -> u16) -> Option<()> {
    if !copy_bool(read, out)? {
        return Some(());
    }
    let len = copy_var_int(read, out)?;
    if len == 0 {
        out.write_string(read.get_str_borrowed().ok()?).ok()?;
    }
    for _ in 1..len {
        let id = u16::try_from(read.get_var_int().ok()?.0).ok()?;
        out.write_var_int(&VarInt(i32::from(map(id)))).ok()?;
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
            let hidden: Vec<_> = (0..read.get_var_int().ok()?.0)
                .map(|_| read.get_var_int().ok())
                .collect::<Option<_>>()?;
            let hidden: Vec<_> = hidden
                .into_iter()
                .filter_map(|id| {
                    let mapped = remap_data_component_type_id_for_version(id.0 as u32, version);
                    (mapped != 0 || id.0 == 0).then_some(mapped as i32)
                })
                .collect();
            out.write_var_int(&VarInt(hidden.len() as i32)).ok()?;
            for id in hidden {
                out.write_var_int(&VarInt(id)).ok()?;
            }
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
            copy_entity_types(read, out, |id| remap_entity_id_for_version(id, version))?;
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
            let hidden: Vec<_> = (0..read.get_var_int().ok()?.0)
                .map(|_| read.get_var_int().ok())
                .collect::<Option<_>>()?;
            let hidden: Vec<_> = hidden
                .into_iter()
                .filter_map(|id| {
                    let mapped = remap_data_component_type_id_from_version(id.0 as u32, version);
                    (mapped != 0 || id.0 == 0).then_some(mapped as i32)
                })
                .collect();
            out.write_var_int(&VarInt(hidden.len() as i32)).ok()?;
            for id in hidden {
                out.write_var_int(&VarInt(id)).ok()?;
            }
        }
        DataComponent::Consumable => {
            let mut prefix = Vec::new();
            prefix.write_f32_be(read.get_f32_be().ok()?).ok()?;
            copy_var_int(read, &mut prefix)?; // animation
            sound_to_current(read, version, &mut prefix)?;
            // The effects end where core's decoder stops, reading the converted prefix first
            let mut chained = std::io::Read::chain(prefix.as_slice(), *read);
            deserialize(id, &mut chained).ok()?;
            let (rest_of_prefix, rest) = chained.into_inner();
            if !rest_of_prefix.is_empty() {
                return None;
            }
            let used = read.len() - rest.len();
            out.extend_from_slice(&prefix);
            out.extend_from_slice(&read[..used]);
            *read = rest;
        }
        DataComponent::Equippable => {
            let format = EquippableFormat::of(version);
            copy_var_int(read, out)?; // slot
            sound_to_current(read, version, out)?;
            copy_optional_string(read, out)?; // asset
            copy_optional_string(read, out)?; // camera overlay
            copy_entity_types(read, out, |id| remap_entity_id_from_version(id, version))?;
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

    use pumpkin_data::data_component_impl::{EquipmentSlot, EquippableImpl, TooltipDisplayImpl};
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

    #[test]
    fn equippable_round_trips_through_26_3() {
        let version = JavaMinecraftVersion::V_26_3;
        let equippable = EquippableImpl {
            slot: &EquipmentSlot::HEAD,
            equip_sound: None,
            asset_id: Some(Cow::Borrowed("minecraft:iron")),
            camera_overlay: None,
            allowed_entities: None,
            dispensable: true,
            swappable: true,
            damage_on_hurt: true,
            equip_on_interact: false,
            can_be_sheared: false,
            shearing_sound: None,
        };
        let current = payload(DataComponent::Equippable, &equippable);
        let mut client = Vec::new();
        from_current(DataComponent::Equippable, &current, version, &mut client).unwrap();

        // Absent sounds become the empty sound
        let mut slice = client.as_slice();
        slice.get_var_int().unwrap();
        assert_eq!(slice.get_var_int().unwrap().0, 0);
        assert_eq!(slice.get_str_borrowed().unwrap(), NO_SOUND);

        let mut read = client.as_slice();
        let mut back = Vec::new();
        to_current(DataComponent::Equippable, &mut read, version, &mut back).unwrap();
        assert!(read.is_empty());
        let mut back = back.as_slice();
        deserialize(DataComponent::Equippable, &mut back).unwrap();
        assert!(back.is_empty());
    }
}
