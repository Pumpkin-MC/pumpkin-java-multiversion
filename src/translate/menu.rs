//! OPEN_SCREEN: menu types and titles.

use pumpkin_data::{packet::CURRENT_MC_VERSION, screen::WindowType};
use pumpkin_protocol::{
    VarInt,
    ser::{NetworkReadExt, NetworkReadSliceExt, NetworkWriteExt},
};
use pumpkin_util::{translation::Locale, version::JavaMinecraftVersion};

use crate::legacy::{LegacyWriteExt, text};

eras! {
    pub enum MenuFormat {
        /// Byte window type, plain title of at most 32 characters, slot count.
        V1_7 = V_1_7_2,
        /// Named window type, text component title, slot count.
        V1_8 = V_1_8,
        /// Menu type registry id; same as 26.4.
        V1_14 = V_1_14,
    }
}

/// Longest title a 1.7 client reads.
const TITLE_1_7_LEN: usize = 32;

/// 26.4's menu types in registry order, with the version that added each. Older registries
/// have the same order.
const MENUS: [(WindowType, JavaMinecraftVersion); 26] = {
    use JavaMinecraftVersion as V;
    use WindowType as W;
    [
        (W::Generic9x1, V::V_1_14),
        (W::Generic9x2, V::V_1_14),
        (W::Generic9x3, V::V_1_14),
        (W::Generic9x4, V::V_1_14),
        (W::Generic9x5, V::V_1_14),
        (W::Generic9x6, V::V_1_14),
        (W::Generic3x3, V::V_1_14),
        (W::Crafter3x3, V::V_1_20_3),
        (W::Jukebox, V::V_26_4),
        (W::Anvil, V::V_1_14),
        (W::Beacon, V::V_1_14),
        (W::BlastFurnace, V::V_1_14),
        (W::BrewingStand, V::V_1_14),
        (W::Crafting, V::V_1_14),
        (W::Enchantment, V::V_1_14),
        (W::Furnace, V::V_1_14),
        (W::Grindstone, V::V_1_14),
        (W::Hopper, V::V_1_14),
        (W::Lectern, V::V_1_14),
        (W::Loom, V::V_1_14),
        (W::Merchant, V::V_1_14),
        (W::ShulkerBox, V::V_1_14),
        (W::Smithing, V::V_1_16),
        (W::Smoker, V::V_1_14),
        (W::CartographyTable, V::V_1_14),
        (W::Stonecutter, V::V_1_14),
    ]
};

/// The client's id of a 26.4 menu type since 1.14.
///
/// `None` when the client has no menu with the same slots. Another one can't stand in: the
/// client fails on content for slots or data its menu doesn't have.
// TODO: the jukebox would fit a 9x3 chest without its container data
fn menu_id(current: usize, version: JavaMinecraftVersion) -> Option<usize> {
    let (menu, since) = *MENUS.get(current)?;
    // The smithing table got its template slot in 1.19.4
    if version < since || menu == WindowType::Smithing && version < JavaMinecraftVersion::V_1_19_4 {
        return None;
    }
    let mut id = MENUS[..current]
        .iter()
        .filter(|(_, since)| version >= *since)
        .count();
    // 1.19.4 has both smithing tables, the old one first
    if version == JavaMinecraftVersion::V_1_19_4 && menu as usize >= WindowType::Smithing as usize {
        id += 1;
    }
    Some(id)
}

/// A window before 1.14.
struct Window {
    /// Window type in 1.7.
    id: u8,
    name: &'static str,
    /// Slots without the player's. Windows whose slots the client keeps itself have none.
    slots: u8,
}

/// The window that shows `menu` before 1.14, `None` when the client has none with its slots.
fn window(menu: WindowType, version: JavaMinecraftVersion) -> Option<Window> {
    use JavaMinecraftVersion as V;
    use WindowType as W;
    let (id, name, slots) = match menu {
        W::Generic9x1 => (0, "minecraft:chest", 9),
        W::Generic9x2 => (0, "minecraft:chest", 18),
        W::Generic9x3 => (0, "minecraft:chest", 27),
        W::Generic9x4 => (0, "minecraft:chest", 36),
        W::Generic9x5 => (0, "minecraft:chest", 45),
        W::Generic9x6 => (0, "minecraft:chest", 54),
        W::ShulkerBox if version >= V::V_1_11 => (0, "minecraft:shulker_box", 27),
        W::ShulkerBox => (0, "minecraft:chest", 27),
        W::Crafting => (1, "minecraft:crafting_table", 0),
        W::Furnace | W::BlastFurnace | W::Smoker => (2, "minecraft:furnace", 3),
        W::Generic3x3 => (3, "minecraft:dispenser", 9),
        // Lapis slot since 1.8
        W::Enchantment if version >= V::V_1_8 => (4, "minecraft:enchanting_table", 0),
        // Fuel slot since 1.9
        W::BrewingStand if version >= V::V_1_9 => (5, "minecraft:brewing_stand", 5),
        W::Merchant => (6, "minecraft:villager", 3),
        W::Beacon => (7, "minecraft:beacon", 1),
        W::Anvil => (8, "minecraft:anvil", 0),
        W::Hopper => (9, "minecraft:hopper", 5),
        W::Enchantment
        | W::BrewingStand
        | W::Crafter3x3
        | W::Jukebox
        | W::Grindstone
        | W::Lectern
        | W::Loom
        | W::Smithing
        | W::CartographyTable
        | W::Stonecutter => return None,
    };
    Some(Window { id, name, slots })
}

/// OPEN_SCREEN: container id, menu type, title. Menus the client lacks are dropped; it then
/// ignores their content too, as it checks the container id.
pub fn open_screen_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let container_id = payload.get_var_int().ok()?;
    let menu = usize::try_from(payload.get_var_int().ok()?.0).ok()?;
    let title = payload.get_component(&CURRENT_MC_VERSION).ok()?;

    let format = MenuFormat::of(version);
    let mut out = Vec::new();
    if format >= MenuFormat::V1_14 {
        out.write_var_int(&container_id).ok()?;
        out.write_var_int(&VarInt(menu_id(menu, version)? as i32))
            .ok()?;
        out.write_component_legacy(&title, &version).ok()?;
        return Some(out);
    }

    let window = window(MENUS.get(menu)?.0, version)?;
    out.write_u8(container_id.0 as u8).ok()?;
    if format == MenuFormat::V1_7 {
        out.write_u8(window.id).ok()?;
        let title: String = text::to_legacy_string(&title, &version, Locale::EnUs)
            .chars()
            .take(TITLE_1_7_LEN)
            .collect();
        out.write_string(&title).ok()?;
        out.write_u8(window.slots).ok()?;
        // The title is the text itself, not a translation key
        out.write_bool(true).ok()?;
    } else {
        out.write_string(window.name).ok()?;
        out.write_component_legacy(&title, &version).ok()?;
        out.write_u8(window.slots).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use pumpkin_protocol::{ClientPacket, java::client::play::COpenScreen};
    use pumpkin_util::text::TextComponent;

    use super::*;
    use crate::legacy::ids;

    fn open(menu: WindowType, title: &str) -> Vec<u8> {
        let title = TextComponent::text(title.to_owned());
        let mut out = Vec::new();
        COpenScreen::new(VarInt(3), VarInt(menu as i32), &title)
            .write_packet_data(&mut out, &CURRENT_MC_VERSION)
            .unwrap();
        out
    }

    #[test]
    fn menus_are_in_registry_order() {
        for (id, (menu, _)) in MENUS.iter().enumerate() {
            assert_eq!(*menu as usize, id);
        }
    }

    /// Ids from the registry reports of the servers.
    #[test]
    fn menu_ids_follow_the_clients_registry() {
        use JavaMinecraftVersion as V;
        use WindowType as W;
        for (version, menu, expected) in [
            (V::V_1_14, W::Generic9x6, Some(5)),
            (V::V_1_14, W::Anvil, Some(7)),
            (V::V_1_14, W::Smoker, Some(20)),
            (V::V_1_14, W::Stonecutter, Some(22)),
            (V::V_1_14, W::Smithing, None),
            (V::V_1_16_4, W::ShulkerBox, Some(19)),
            (V::V_1_16_4, W::Smithing, None),
            (V::V_1_16_4, W::Smoker, Some(21)),
            (V::V_1_19_4, W::ShulkerBox, Some(19)),
            (V::V_1_19_4, W::Smithing, Some(21)),
            (V::V_1_19_4, W::Stonecutter, Some(24)),
            (V::V_1_20, W::Smithing, Some(20)),
            (V::V_1_20_2, W::Crafter3x3, None),
            (V::V_1_20_3, W::Crafter3x3, Some(7)),
            (V::V_1_20_3, W::Stonecutter, Some(24)),
            (V::V_26_3, W::Jukebox, None),
            (V::V_26_3, W::Anvil, Some(8)),
        ] {
            assert_eq!(
                menu_id(menu as usize, version),
                expected,
                "{menu:?} {version}"
            );
        }
        for id in 0..MENUS.len() {
            assert_eq!(menu_id(id, CURRENT_MC_VERSION), Some(id));
        }
    }

    #[test]
    fn title_is_json_before_1_20_3() {
        let version = JavaMinecraftVersion::V_1_16_4;
        let out = open_screen_from_current(&open(WindowType::Generic9x3, "Chest"), version);
        let out = out.unwrap();
        let mut read = out.as_slice();
        assert_eq!(read.get_var_int().unwrap(), VarInt(3));
        assert_eq!(read.get_var_int().unwrap(), VarInt(2));
        assert!(read.get_str_borrowed().unwrap().contains("Chest"));
        assert!(read.is_empty());
    }

    #[test]
    fn windows_have_a_name_and_slots_before_1_14() {
        let version = JavaMinecraftVersion::V_1_12_2;
        let out =
            open_screen_from_current(&open(WindowType::Generic9x6, "Large"), version).unwrap();
        let mut read = out.as_slice();
        assert_eq!(read.get_u8().unwrap(), 3);
        assert_eq!(read.get_str_borrowed().unwrap(), "minecraft:chest");
        assert!(read.get_str_borrowed().unwrap().contains("Large"));
        assert_eq!(read, [54]);

        assert!(open_screen_from_current(&open(WindowType::Loom, "Loom"), version).is_none());
    }

    #[test]
    fn titles_are_cut_in_1_7() {
        let version = JavaMinecraftVersion::V_1_7_6;
        let current = open(WindowType::Hopper, &"é".repeat(40));
        let out = open_screen_from_current(&current, version).unwrap();
        let mut read = out.as_slice();
        assert_eq!(read.get_u8().unwrap(), 3);
        assert_eq!(read.get_u8().unwrap(), 9);
        assert_eq!(read.get_str_borrowed().unwrap(), "é".repeat(32));
        assert_eq!(read, [5, 1]);
    }

    #[test]
    fn every_version_has_the_packet() {
        for &version in crate::legacy::KNOWN_VERSIONS {
            assert_ne!(ids::clientbound::play::OPEN_SCREEN.to_id(version), -1);
        }
        let id = |version| ids::clientbound::play::OPEN_SCREEN.to_id(version);
        assert_eq!(id(JavaMinecraftVersion::V_1_16_4), 0x2D);
        assert_eq!(id(JavaMinecraftVersion::V_1_12_2), 0x13);
        assert_eq!(id(JavaMinecraftVersion::V_1_8), 0x2D);
    }
}
