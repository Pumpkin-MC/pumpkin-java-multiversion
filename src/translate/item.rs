use pumpkin_data::{
    data_component::DataComponent,
    data_component_impl::{
        BundleContentsImpl, ContainerImpl, CustomModelDataImpl, DataComponentImpl,
    },
    item_stack::ItemStack,
};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_protocol::{
    VarInt,
    codec::data_component::serialize,
    ser::{NetworkWriteExt, WritingError},
};
use pumpkin_util::version::JavaMinecraftVersion;

use crate::legacy::text;
use crate::remap::{
    data_component_type_id_remap::remap_data_component_type_id_for_version,
    item_id_remap::{remap_item_id_for_version, remap_item_id_from_version},
};
use crate::translate::nbt::write_item_nbt;

pub mod component;
pub mod name;
mod spawn_egg;

use spawn_egg::SPAWN_EGG;

fn is_spawn_egg(id: u16, version: JavaMinecraftVersion) -> bool {
    remap_item_id_for_version(id, version) >> 4 == SPAWN_EGG
}

/// Id and damage before 1.13 of a 26.4 item, `None` when the client has no such item.
fn damaged_item_id(id: u16, version: JavaMinecraftVersion) -> Option<(u16, u16)> {
    let packed = remap_item_id_for_version(id, version);
    match packed >> 4 {
        _ if packed == 0 => None,
        SPAWN_EGG => Some((SPAWN_EGG, spawn_egg::damage(id, version))),
        id => Some((id, packed & 0xF)),
    }
}

/// The 26.4 id of an item before 1.13, `0` when unknown.
pub fn damaged_item_id_to_current(
    id: u16,
    damage: i16,
    nbt: Option<&NbtCompound>,
    version: JavaMinecraftVersion,
) -> u16 {
    if id == SPAWN_EGG {
        return spawn_egg::to_current(damage, nbt, version)
            .or_else(|| {
                name::original_item(nbt?)
                    .filter(|item| is_spawn_egg(item.id, version))
                    .map(|item| item.id)
            })
            .unwrap_or(0);
    }
    let Some(packed) = id.checked_mul(16) else {
        return 0;
    };
    let variant = u16::try_from(damage)
        .ok()
        .filter(|damage| *damage <= 0xF)
        .map_or(0, |damage| {
            remap_item_id_from_version(packed | damage, version)
        });
    if variant != 0 {
        return variant;
    }
    // Not a variant but the wear of a tool, a map number or a potion
    remap_item_id_from_version(packed, version)
}

/// Client component id, `None` when the component does not exist for the client.
pub(crate) fn component_id_for_version(id: u8, version: JavaMinecraftVersion) -> Option<i32> {
    let mapped = remap_data_component_type_id_for_version(u32::from(id), version);
    (mapped != 0 || id == 0).then_some(mapped as i32)
}

eras! {
    pub enum ItemFormat {
        /// Short id (-1 empty), count, damage, NBT.
        V1_7 = V_1_7_2,
        /// Damage moved into NBT.
        V1_13 = V_1_13,
        /// Present flag, var int id, count, NBT.
        V1_13_2 = V_1_13_2,
        /// Count (0 empty), id, component patch.
        V1_20_5 = V_1_20_5,
    }
}

eras! {
    pub enum NestedItemFormat {
        /// `ItemStack`: count, id, component patch; containers mark empty slots with count 0.
        V1_20_5 = V_1_20_5,
        /// `ItemStackTemplate`: id, count, component patch; containers use a present flag.
        V26_1 = V_26_1,
    }
}

eras! {
    pub enum CustomModelDataFormat {
        /// One var int.
        V1_20_5 = V_1_20_5,
        /// Float, flag, string and color lists; same as 26.4.
        V1_21_4 = V_1_21_4,
    }
}

/// A 26.4 item stack in the client's `ItemStack` layout, with the client's item and component ids.
pub fn write_item_for_version(
    stack: &ItemStack,
    version: JavaMinecraftVersion,
    write: &mut Vec<u8>,
) -> Result<(), WritingError> {
    let format = ItemFormat::of(version);
    if format == ItemFormat::V1_7 {
        return write_damaged(stack, version, write);
    }
    let item_id = remap_item_id_for_version(stack.item.id, version);
    if stack.is_empty() {
        return match format {
            ItemFormat::V1_7 | ItemFormat::V1_13 => write.write_i16_be(-1),
            ItemFormat::V1_13_2 => write.write_bool(false),
            ItemFormat::V1_20_5 => write.write_var_int(&VarInt(0)),
        };
    }
    match format {
        ItemFormat::V1_7 | ItemFormat::V1_13 => {
            write.write_i16_be(item_id as i16)?;
            write.write_i8(stack.item_count as i8)?;
            write_nbt(stack, version, write)
        }
        ItemFormat::V1_13_2 => {
            write.write_bool(true)?;
            write.write_var_int(&VarInt::from(item_id))?;
            write.write_i8(stack.item_count as i8)?;
            write_nbt(stack, version, write)
        }
        ItemFormat::V1_20_5 => write_patched(stack, item_id, version, write),
    }
}

/// `ItemFormat::V1_7`: id, count, damage, NBT.
fn write_damaged(
    stack: &ItemStack,
    version: JavaMinecraftVersion,
    write: &mut Vec<u8>,
) -> Result<(), WritingError> {
    let item = damaged_item_id(stack.item.id, version).filter(|_| !stack.is_empty());
    let Some((id, damage)) = item else {
        return write.write_i16_be(-1);
    };
    write.write_i16_be(id as i16)?;
    write.write_i8(stack.item_count as i8)?;
    write.write_i16_be(damage as i16)?;
    write_nbt(stack, version, write)
}

/// The item NBT before 1.20.5.
// TODO: only name, lore and the entity of spawn eggs; enchantments, wear, colors, contents and the
// like are missing
fn write_nbt(
    stack: &ItemStack,
    version: JavaMinecraftVersion,
    write: &mut Vec<u8>,
) -> Result<(), WritingError> {
    let mut nbt = name::display_nbt(stack, version);
    if let Some(egg) = spawn_egg::nbt(stack.item.id, version) {
        nbt.get_or_insert_default()
            .child_tags
            .extend(egg.child_tags);
    }
    write_item_nbt(nbt, version, write).map_err(WritingError::IoError)
}

/// `ItemFormat::V1_20_5`: count, id, component patch.
fn write_patched(
    stack: &ItemStack,
    item_id: u16,
    version: JavaMinecraftVersion,
    write: &mut Vec<u8>,
) -> Result<(), WritingError> {
    write.write_var_int(&VarInt::from(stack.item_count))?;
    write.write_var_int(&VarInt::from(item_id))?;
    write_patch(stack, version, write)
}

/// A non-empty 26.4 item stack as an `ItemStackTemplate` (26.1+): id, count, component patch.
pub fn write_template_for_version(
    stack: &ItemStack,
    version: JavaMinecraftVersion,
    write: &mut Vec<u8>,
) -> Result<(), WritingError> {
    let item_id = remap_item_id_for_version(stack.item.id, version);
    write.write_var_int(&VarInt::from(item_id))?;
    write.write_var_int(&VarInt::from(stack.item_count))?;
    write_patch(stack, version, write)
}

/// Added and removed components with the client's component ids and payloads.
fn write_patch(
    stack: &ItemStack,
    version: JavaMinecraftVersion,
    write: &mut Vec<u8>,
) -> Result<(), WritingError> {
    let mut added = 0;
    let mut added_out = Vec::new();
    for (id, data) in &stack.patch {
        let Some(data) = data else { continue };
        let Some(client_id) = component_id_for_version(id.to_id(), version) else {
            continue;
        };
        let mut payload = Vec::new();
        if write_component(*id, data.as_ref(), version, &mut payload)? {
            added_out.write_var_int(&VarInt(client_id))?;
            added_out.extend_from_slice(&payload);
            added += 1;
        }
    }
    let has_name = |(id, _): &(DataComponent, _)| *id == DataComponent::ItemName;
    if !stack.patch.iter().any(has_name)
        && let Some(name) = name::substituted_name(stack.item, version)
        && let Some(client_id) = component_id_for_version(DataComponent::ItemName.to_id(), version)
    {
        added_out.write_var_int(&VarInt(client_id))?;
        added_out.extend_from_slice(&text::encode(&name, &version));
        added += 1;
    }
    let removed: Vec<_> = stack
        .patch
        .iter()
        .filter(|(_, data)| data.is_none())
        .filter_map(|(id, _)| component_id_for_version(id.to_id(), version))
        .collect();

    write.write_var_int(&VarInt(added))?;
    write.write_var_int(&VarInt(removed.len() as i32))?;
    write.extend_from_slice(&added_out);
    for client_id in removed {
        write.write_var_int(&VarInt(client_id))?;
    }
    Ok(())
}

/// A component payload in the client's format, `false` when the client cannot hold it.
// TODO: only custom model data, nested items and the components in `component` are converted,
// the rest keep the 26.4 format.
fn write_component(
    id: DataComponent,
    data: &dyn DataComponentImpl,
    version: JavaMinecraftVersion,
    write: &mut Vec<u8>,
) -> Result<bool, WritingError> {
    let nested = NestedItemFormat::of(version);
    let any = data.as_any();
    if let Some(model) = any.downcast_ref::<CustomModelDataImpl>()
        && CustomModelDataFormat::of(version) == CustomModelDataFormat::V1_20_5
    {
        // The first float, as ViaBackwards maps it
        let Some(&first) = model.floats.first() else {
            return Ok(false);
        };
        write.write_var_int(&VarInt(first as i32))?;
    } else if let Some(bundle) = any.downcast_ref::<BundleContentsImpl>() {
        write.write_var_int(&VarInt(bundle.items.len() as i32))?;
        for item in &bundle.items {
            write_nested_item(item, version, write)?;
        }
    } else if let Some(container) = any.downcast_ref::<ContainerImpl>() {
        let len = container
            .items
            .iter()
            .map(|(slot, _)| usize::from(*slot) + 1)
            .max()
            .unwrap_or(0);
        write.write_var_int(&VarInt(len as i32))?;
        for slot in 0..len {
            let item = container
                .items
                .iter()
                .find(|(item_slot, item)| usize::from(*item_slot) == slot && !item.is_empty());
            match (item, nested) {
                (Some((_, item)), NestedItemFormat::V1_20_5) => {
                    write_item_for_version(item, version, write)?;
                }
                (Some((_, item)), NestedItemFormat::V26_1) => {
                    write.write_bool(true)?;
                    write_template_for_version(item, version, write)?;
                }
                (None, NestedItemFormat::V1_20_5) => write.write_var_int(&VarInt(0))?,
                (None, NestedItemFormat::V26_1) => write.write_bool(false)?,
            }
        }
    } else if nested == NestedItemFormat::V1_20_5 && id == DataComponent::ChargedProjectiles {
        // Core keeps no projectile stacks, and an empty `ItemStack` fails to decode
        write.write_var_int(&VarInt(0))?;
    } else if nested == NestedItemFormat::V1_20_5 && id == DataComponent::UseRemainder {
        // Core keeps no remainder stack
        return Ok(false);
    } else if component::differs(id, version) {
        let mut current = Vec::new();
        serialize(id, data, &mut current)?;
        component::from_current(id, &current, version, write)
            .ok_or_else(|| WritingError::Message(format!("unreadable {id:?} payload")))?;
    } else {
        serialize(id, data, write)?;
    }
    Ok(true)
}

/// A non-empty stack inside a component.
fn write_nested_item(
    stack: &ItemStack,
    version: JavaMinecraftVersion,
    write: &mut Vec<u8>,
) -> Result<(), WritingError> {
    match NestedItemFormat::of(version) {
        NestedItemFormat::V1_20_5 => write_item_for_version(stack, version, write),
        NestedItemFormat::V26_1 => write_template_for_version(stack, version, write),
    }
}

#[cfg(test)]
mod tests {
    use pumpkin_data::{
        data_component_impl::{ItemNameImpl, TooltipDisplayImpl},
        item::Item,
    };

    use super::*;

    fn var_ints(values: &[i32]) -> Vec<u8> {
        let mut out = Vec::new();
        for &value in values {
            out.write_var_int(&VarInt(value)).unwrap();
        }
        out
    }

    fn client_component(id: DataComponent, version: JavaMinecraftVersion) -> i32 {
        component_id_for_version(id.to_id(), version).unwrap()
    }

    #[test]
    fn substituted_items_carry_their_name_as_a_component() {
        let version = JavaMinecraftVersion::V_1_21_7;
        let axe = &Item::COPPER_AXE;
        let mut stack = ItemStack::new(1, axe);
        let name = client_component(DataComponent::ItemName, version);
        let mut expected = var_ints(&[1, client_item(axe, version), 1, 0, name]);
        let shown = name::substituted_name(axe, version).unwrap();
        expected.extend_from_slice(&text::encode(&shown, &version));
        assert_eq!(written(&stack, version), expected);

        // A name of its own comes first
        stack.set_data_component(ItemNameImpl { name: "Axe".into() });
        let copper = "Copper Axe".as_bytes();
        let out = written(&stack, version);
        assert!(!out.windows(copper.len()).any(|bytes| bytes == copper));
    }

    fn client_item(item: &Item, version: JavaMinecraftVersion) -> i32 {
        i32::from(remap_item_id_for_version(item.id, version))
    }

    fn written(stack: &ItemStack, version: JavaMinecraftVersion) -> Vec<u8> {
        let mut out = Vec::new();
        write_item_for_version(stack, version, &mut out).unwrap();
        out
    }

    fn model_data(floats: Vec<f32>) -> ItemStack {
        let mut stack = ItemStack::new(1, &Item::DIRT);
        stack.set_data_component(CustomModelDataImpl {
            floats,
            flags: vec![true],
            strings: Vec::new(),
            colors: Vec::new(),
        });
        stack
    }

    #[test]
    fn components_26_4_changed_get_the_clients_layout() {
        let mut stack = ItemStack::new(1, &Item::DIRT);
        stack.set_data_component(TooltipDisplayImpl {
            split_lines: true,
            hide_tooltip: true,
            hidden_components: Vec::new().into(),
        });
        let version = JavaMinecraftVersion::V_26_3;
        let id = client_component(DataComponent::TooltipDisplay, version);
        // Count, id, one added component: hide tooltip, nothing hidden
        let expected = var_ints(&[1, client_item(&Item::DIRT, version), 1, 0, id, 1, 0]);
        assert_eq!(written(&stack, version), expected);
    }

    #[test]
    fn items_before_1_13_are_id_and_damage() {
        use JavaMinecraftVersion as V;

        // From the items and the flattening fix of the 1.12.2 and 1.13 clients
        for (item, id, damage) in [
            (&Item::STONE, 1, 0),
            (&Item::GRANITE, 1, 1),
            (&Item::LIME_WOOL, 35, 5),
            (&Item::OAK_DOOR, 324, 0),
            (&Item::DIAMOND_PICKAXE, 278, 0),
            (&Item::LAPIS_LAZULI, 351, 4),
            (&Item::CREEPER_HEAD, 397, 4),
            (&Item::MUSIC_DISC_WAIT, 2267, 0),
        ] {
            let [high, low] = u16::to_be_bytes(id);
            let stack = ItemStack::new(5, item);
            for version in [V::V_1_8, V::V_1_12_2] {
                assert_eq!(written(&stack, version), [high, low, 5, 0, damage, 0]);
            }
            // 1.7 has no granite
            if item.id != Item::GRANITE.id {
                assert_eq!(
                    written(&stack, V::V_1_7_6),
                    [high, low, 5, 0, damage, 0xFF, 0xFF]
                );
            }
            assert_eq!(
                damaged_item_id_to_current(id, i16::from(damage), None, V::V_1_12_2),
                item.id,
                "{id}:{damage}"
            );
        }
        // Only the name tells apart the eggs the client lacks
        let [high, low] = SPAWN_EGG.to_be_bytes();
        for (item, text, named) in [
            (&Item::PIG_SPAWN_EGG, "minecraft:pig", false),
            (&Item::WARDEN_SPAWN_EGG, "§rWarden Spawn Egg", true),
        ] {
            let egg = written(&ItemStack::new(5, item), V::V_1_12_2);
            assert_eq!(egg[..5], [high, low, 5, 0, 0]);
            let has = |text: &str| {
                egg.windows(text.len())
                    .any(|bytes| bytes == text.as_bytes())
            };
            assert!(has(text));
            assert_eq!(has("Name"), named);
        }
        assert_eq!(
            written(&ItemStack::new(0, &Item::AIR), V::V_1_12_2),
            [0xFF, 0xFF]
        );
    }

    #[test]
    fn damage_before_1_13_can_be_wear() {
        let version = JavaMinecraftVersion::V_1_12_2;
        for wear in [3, 1000] {
            assert_eq!(
                damaged_item_id_to_current(278, wear, None, version),
                Item::DIAMOND_PICKAXE.id
            );
        }
        // A creeper egg before 1.9, not another item's variant
        assert_eq!(damaged_item_id_to_current(SPAWN_EGG, 50, None, version), 0);
        assert_eq!(
            damaged_item_id_to_current(SPAWN_EGG, 50, None, JavaMinecraftVersion::V_1_8),
            Item::CREEPER_SPAWN_EGG.id
        );
    }

    #[test]
    fn custom_model_data_becomes_its_first_float() {
        let version = JavaMinecraftVersion::V_1_21_2;
        let dirt = client_item(&Item::DIRT, version);
        let model = client_component(DataComponent::CustomModelData, version);
        assert_eq!(
            written(&model_data(vec![7.9, 2.0]), version),
            var_ints(&[1, dirt, 1, 0, model, 7])
        );
        // Nothing to map without a float
        assert_eq!(
            written(&model_data(Vec::new()), version),
            var_ints(&[1, dirt, 0, 0])
        );
    }

    #[test]
    fn custom_model_data_lists_since_1_21_4() {
        let version = JavaMinecraftVersion::V_1_21_4;
        let stack = model_data(vec![7.9]);
        let mut expected = var_ints(&[
            1,
            client_item(&Item::DIRT, version),
            1,
            0,
            client_component(DataComponent::CustomModelData, version),
        ]);
        serialize(
            DataComponent::CustomModelData,
            stack.patch[0].1.as_deref().unwrap(),
            &mut expected,
        )
        .unwrap();
        assert_eq!(written(&stack, version), expected);
    }

    fn bundle() -> ItemStack {
        let mut stack = ItemStack::new(1, &Item::BUNDLE);
        stack.set_data_component(BundleContentsImpl {
            items: vec![ItemStack::new(2, &Item::DIRT)],
            selected_item: -1,
        });
        stack
    }

    #[test]
    fn bundle_items_are_client_stacks() {
        for (version, inner) in [
            // count, id, patch
            (JavaMinecraftVersion::V_1_21_11, [2, -1]),
            // id, count, patch
            (JavaMinecraftVersion::V_26_2, [-1, 2]),
        ] {
            let dirt = client_item(&Item::DIRT, version);
            let inner = inner.map(|value| if value == -1 { dirt } else { value });
            let mut expected = var_ints(&[
                1,
                client_item(&Item::BUNDLE, version),
                1,
                0,
                client_component(DataComponent::BundleContents, version),
                1,
            ]);
            expected.extend(var_ints(&inner));
            expected.extend(var_ints(&[0, 0]));
            assert_eq!(written(&bundle(), version), expected, "{version}");
        }
    }
}
