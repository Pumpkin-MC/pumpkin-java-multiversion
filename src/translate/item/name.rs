//! Item names and lore, and the name of items a client gets another item for.

use pumpkin_data::{
    data_component::DataComponent,
    data_component_impl::{ItemNameImpl, LoreImpl},
    item::Item,
    item_stack::ItemStack,
};
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_protocol::{
    VarInt,
    ser::{NetworkReadSliceExt, NetworkWriteExt},
};
use pumpkin_util::{
    text::TextComponent,
    translation::{Locale, get_translation},
    version::JavaMinecraftVersion,
};

use crate::legacy::text;
use crate::remap::item_id_remap::{remap_item_id_for_version, remap_item_id_from_version};

eras! {
    enum DisplayFormat {
        /// Texts with `§` codes.
        V1_7 = V_1_7_2,
        /// JSON name.
        V1_13 = V_1_13,
        /// JSON name and lore.
        V1_14 = V_1_14,
    }
}

/// An item name in English. Core keeps a translation key or plain text.
fn english(name: &str) -> TextComponent {
    let key = format!("minecraft:{name}");
    let text = get_translation(&key, Locale::EnUs);
    // An unknown key comes back as it is, in lower case
    if text == key.to_lowercase() {
        return TextComponent::text(name.to_owned());
    }
    TextComponent::text(text)
}

/// English name of an item the client shows as another one, such as a copper axe as an iron
/// axe. `None` when the client has the item.
// TODO: the player's language; the client has no text of its own for the item
pub fn substituted_name(item: &Item, version: JavaMinecraftVersion) -> Option<TextComponent> {
    if super::spawn_egg::client_has(item.id, version) {
        return None;
    }
    let client_id = remap_item_id_for_version(item.id, version);
    if client_id == 0 || remap_item_id_from_version(client_id, version) == item.id {
        return None;
    }
    let key = item
        .components
        .iter()
        .find(|(id, _)| *id == DataComponent::ItemName)
        .and_then(|(_, name)| name.as_any().downcast_ref::<ItemNameImpl>())?;
    Some(english(&key.name))
}

/// The item a client holds as `item` under the name of [`substituted_name`], from its `name`
/// payload.
pub fn substituted_item(item: u16, mut name: &[u8], version: JavaMinecraftVersion) -> Option<u16> {
    let name = name
        .get_component(&pumpkin_data::packet::CURRENT_MC_VERSION)
        .ok()?
        .get_text();
    let client_id = remap_item_id_for_version(item, version);
    (0..).map_while(Item::from_id).find_map(|other| {
        let shown_the_same = remap_item_id_for_version(other.id, version) == client_id;
        (shown_the_same && substituted_name(other, version)?.get_text() == name).then_some(other.id)
    })
}

/// The name in the patch, else the one of a substituted item.
fn name(stack: &ItemStack, version: JavaMinecraftVersion) -> Option<Name> {
    if let Some(custom) = stack.get_custom_name() {
        return Some(Name::Custom(custom.clone()));
    }
    let patched = stack.patch.iter().find_map(|(_, data)| {
        let name = data.as_ref()?.as_any().downcast_ref::<ItemNameImpl>()?;
        Some(english(&name.name))
    });
    patched
        .or_else(|| substituted_name(stack.item, version))
        .map(Name::Item)
}

enum Name {
    /// Given by a player: in italics.
    Custom(TextComponent),
    Item(TextComponent),
}

/// Item NBT key for the 26.4 item behind another one. Creative clients send it back.
const SUBSTITUTED_ITEM: &str = "pumpkin:item";

/// The 26.4 item the client got another one for.
pub fn original_item(nbt: &NbtCompound) -> Option<&'static Item> {
    Item::from_registry_key(nbt.get_string(SUBSTITUTED_ITEM)?)
}

/// Name and lore as the item NBT before 1.20.5, `None` without any.
pub fn display_nbt(stack: &ItemStack, version: JavaMinecraftVersion) -> Option<NbtCompound> {
    let format = DisplayFormat::of(version);
    let legacy = |text: &TextComponent| text::to_legacy_string(text, &version, Locale::EnUs);
    let mut display = NbtCompound::new();

    if let Some(name) = name(stack, version) {
        let name = match (name, format) {
            (Name::Custom(name), DisplayFormat::V1_7) => legacy(&name),
            // Older clients show every name of the NBT in italics
            (Name::Item(name), DisplayFormat::V1_7) => format!("§r{}", legacy(&name)),
            (Name::Custom(name), _) => text::to_json(&name, &version),
            (Name::Item(mut name), _) => {
                name.0.style.italic = Some(false);
                text::to_json(&name, &version)
            }
        };
        display.put_string("Name", name);
    }
    let lore = stack
        .get_data_component::<LoreImpl>()
        .map_or(&[][..], |lore| &lore.lines);
    if !lore.is_empty() {
        let lines = lore.iter().map(|line| {
            let line = if format >= DisplayFormat::V1_14 {
                text::to_json(line, &version)
            } else {
                legacy(line)
            };
            NbtTag::String(line.into())
        });
        display.put("Lore", NbtTag::List(lines.collect()));
    }

    let mut nbt = NbtCompound::new();
    if !display.child_tags.is_empty() {
        nbt.put_compound("display", display);
    }
    if substituted_name(stack.item, version).is_some() {
        nbt.put_string(SUBSTITUTED_ITEM, stack.item.registry_key.to_string());
    }
    (!nbt.child_tags.is_empty()).then_some(nbt)
}

/// Name and lore of an item from a client before 1.20.5, by its NBT. `item` becomes the one the
/// client got another item for, whose name is no custom one.
pub fn display_to_current(
    nbt: &NbtCompound,
    version: JavaMinecraftVersion,
    item: &mut u16,
) -> Display {
    let format = DisplayFormat::of(version);
    let original = original_item(nbt).filter(|original| {
        remap_item_id_for_version(original.id, version) == remap_item_id_for_version(*item, version)
    });
    let substituted = original.is_some();
    if let Some(original) = original {
        *item = original.id;
    }
    let Some(display) = nbt.get_compound("display") else {
        return Display::default();
    };
    let mut name = display.get_string("Name").and_then(|name| {
        if format == DisplayFormat::V1_7 {
            return Some(from_legacy(name));
        }
        serde_json::from_str::<TextComponent>(name).ok()
    });
    if substituted
        && let Some(current) = Item::from_id(*item)
        && name.clone().map(TextComponent::get_text)
            == substituted_name(current, version).map(TextComponent::get_text)
    {
        name = None;
    }

    let mut lore = Vec::new();
    if let Some(NbtTag::List(lines)) = display.get("Lore") {
        for line in lines {
            let NbtTag::String(line) = line else { continue };
            lore.push(if format >= DisplayFormat::V1_14 {
                let Ok(line) = serde_json::from_str(line) else {
                    continue;
                };
                line
            } else {
                from_legacy(line)
            });
        }
    }
    // Core rejects stacks with more
    lore.truncate(LoreImpl::MAX_LINES);
    Display { name, lore }
}

#[derive(Default)]
pub struct Display {
    name: Option<TextComponent>,
    lore: Vec<TextComponent>,
}

impl Display {
    /// As the component patch of a 26.4 untrusted stack: counts, then each component with its
    /// length.
    pub fn write_untrusted_patch(&self, out: &mut Vec<u8>) -> Option<()> {
        let mut added = Vec::new();
        if let Some(name) = &self.name {
            added.push((DataComponent::CustomName, name.encode().to_vec()));
        }
        if !self.lore.is_empty() {
            let mut lines = Vec::new();
            lines
                .write_var_int(&VarInt(i32::try_from(self.lore.len()).ok()?))
                .ok()?;
            for line in &self.lore {
                lines.extend_from_slice(&line.encode());
            }
            added.push((DataComponent::Lore, lines));
        }
        out.write_var_int(&VarInt(added.len() as i32)).ok()?;
        out.write_var_int(&VarInt(0)).ok()?;
        for (id, payload) in added {
            out.write_var_int(&VarInt(i32::from(id.to_id()))).ok()?;
            out.write_var_int(&VarInt(i32::try_from(payload.len()).ok()?))
                .ok()?;
            out.extend_from_slice(&payload);
        }
        Some(())
    }
}

fn from_legacy(text: &str) -> TextComponent {
    if text.contains('§') {
        TextComponent::from_legacy_string(text)
    } else {
        TextComponent::text(text.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use JavaMinecraftVersion as V;

    use super::*;

    fn display(stack: &ItemStack, version: V) -> NbtCompound {
        let Some(nbt) = display_nbt(stack, version) else {
            panic!("no NBT for {version}");
        };
        nbt.get_compound("display").unwrap().clone()
    }

    #[test]
    fn substituted_items_keep_their_name() {
        let axe = ItemStack::new(1, &Item::COPPER_AXE);
        for version in [V::V_1_7_6, V::V_1_9, V::V_1_12_2] {
            assert_eq!(
                display(&axe, version).get_string("Name"),
                Some("§rCopper Axe")
            );
        }
        for version in [V::V_1_13, V::V_1_16_4, V::V_1_20_3] {
            let name = display(&axe, version);
            let name = name.get_string("Name").unwrap();
            assert!(name.contains("Copper Axe"), "{version}: {name}");
            assert!(name.contains(r#""italic":false"#), "{version}: {name}");
        }
        assert!(substituted_name(&Item::COPPER_AXE, V::V_1_21_7).is_some());
        assert!(substituted_name(&Item::COPPER_AXE, V::V_1_21_9).is_none());
    }

    #[test]
    fn items_the_client_has_need_no_name() {
        for item in [&Item::DIRT, &Item::IRON_AXE, &Item::LIME_WOOL, &Item::AIR] {
            for &version in crate::legacy::KNOWN_VERSIONS {
                assert!(substituted_name(item, version).is_none(), "{version}");
            }
        }
        let stack = ItemStack::new(1, &Item::DIRT);
        assert!(display_nbt(&stack, V::V_1_16_4).is_none());
    }

    #[test]
    fn the_name_finds_the_substituted_item() {
        let version = V::V_1_21_7;
        let shown = remap_item_id_from_version(
            remap_item_id_for_version(Item::COPPER_AXE.id, version),
            version,
        );
        let name = substituted_name(&Item::COPPER_AXE, version).unwrap();
        let name = text::encode(&name, &version);
        assert_eq!(
            substituted_item(shown, &name, version),
            Some(Item::COPPER_AXE.id)
        );
        let name = text::encode(&TextComponent::text("Mine"), &version);
        assert_eq!(substituted_item(shown, &name, version), None);
    }

    #[test]
    fn custom_names_and_lore_follow_the_version() {
        let mut stack = ItemStack::new(1, &Item::COPPER_AXE);
        stack.set_custom_name("Holz".to_string());
        stack.set_data_component(LoreImpl {
            lines: vec![TextComponent::text("alt").bold()],
        });
        let lore = |version| match display(&stack, version).get("Lore") {
            Some(NbtTag::List(lines)) => match &lines[..] {
                [NbtTag::String(line)] => line.to_string(),
                lines => panic!("{lines:?}"),
            },
            lore => panic!("{lore:?}"),
        };
        let name = display(&stack, V::V_1_12_2);
        assert_eq!(name.get_string("Name"), Some("Holz"));
        assert_eq!(lore(V::V_1_12_2), "§lalt");

        // JSON names came before JSON lore
        let name = display(&stack, V::V_1_13);
        let name = name.get_string("Name").unwrap();
        assert!(name.contains("Holz") && !name.contains("italic"), "{name}");
        assert_eq!(lore(V::V_1_13), "§lalt");
        assert!(lore(V::V_1_14).contains(r#""bold":true"#));
    }
}
