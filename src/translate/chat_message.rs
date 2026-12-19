//! Chat messages: PLAYER_CHAT and DISGUISED_CHAT.
//!
//! Core writes both in 26.4's layout for every client. Since 1.19.3 clients keep the packets in
//! their own layout, signatures included; older clients get the decorated message as system
//! chat, the way their chat type would show it.

use pumpkin_data::packet::CURRENT_MC_VERSION;
use pumpkin_protocol::{
    VarInt,
    codec::bit_set::BitSet,
    java::client::play::FilterType,
    ser::{NetworkReadExt, NetworkReadSliceExt, NetworkWriteExt},
};
use pumpkin_util::{
    text::{TextComponent, color::NamedColor},
    version::JavaMinecraftVersion,
};

use crate::legacy::{LegacyWriteExt, ids, write_bit_set_legacy};
use crate::translate::{chat::system_chat_for_version, registry};

eras! {
    pub enum ChatFormat {
        /// No PLAYER_CHAT or DISGUISED_CHAT in today's layout: system chat.
        System = V_1_7_2,
        /// Signed messages with an index and the last seen signatures; chat type registry ids.
        V1_19_3 = V_1_19_3,
        /// Chat types as holders, the registry id plus one.
        V1_20_5 = V_1_20_5,
        /// PLAYER_CHAT starts with the global index; same as 26.4.
        V1_21_5 = V_1_21_5,
    }
}

/// Signature length of a signed message.
const SIGNATURE_LEN: usize = 256;

/// The part of `start` that reading advanced past, `rest` being what is left.
fn consumed<'a>(start: &'a [u8], rest: &[u8]) -> &'a [u8] {
    &start[..start.len() - rest.len()]
}

fn read_optional_component(read: &mut &[u8]) -> Option<Option<TextComponent>> {
    if read.get_bool().ok()? {
        Some(Some(read.get_component(&CURRENT_MC_VERSION).ok()?))
    } else {
        Some(None)
    }
}

fn read_filter(read: &mut &[u8]) -> Option<FilterType> {
    Some(match read.get_var_int().ok()?.0 {
        0 => FilterType::PassThrough,
        1 => FilterType::FullyFiltered,
        2 => FilterType::PartiallyFiltered(
            BitSet::decode_with_version(read, &CURRENT_MC_VERSION).ok()?,
        ),
        _ => return None,
    })
}

fn write_filter(
    filter: &FilterType,
    version: JavaMinecraftVersion,
    out: &mut Vec<u8>,
) -> Option<()> {
    match filter {
        FilterType::PassThrough => out.write_var_int(&VarInt(0)).ok(),
        FilterType::FullyFiltered => out.write_var_int(&VarInt(1)).ok(),
        FilterType::PartiallyFiltered(mask) => {
            out.write_var_int(&VarInt(2)).ok()?;
            write_bit_set_legacy(out, mask, &version).ok()
        }
    }
}

/// `message` with a `#` for every filtered UTF-16 unit, like the client's filter.
fn masked(message: &str, mask: &BitSet) -> String {
    let units: Vec<u16> = message
        .encode_utf16()
        .enumerate()
        .map(|(index, unit)| {
            if mask.get_bit(index) {
                u16::from(b'#')
            } else {
                unit
            }
        })
        .collect();
    String::from_utf16_lossy(&units)
}

/// A chat type holder's registry id; `None` for an inline chat type, which core never sends.
fn read_chat_type(read: &mut &[u8]) -> Option<u32> {
    let holder = read.get_var_int().ok()?.0;
    u32::try_from(holder.checked_sub(1)?).ok()
}

/// Who sent a message and to whom, with its chat type.
struct Bound {
    chat_type: u32,
    sender_name: TextComponent,
    target_name: Option<TextComponent>,
}

impl Bound {
    fn read(read: &mut &[u8]) -> Option<Self> {
        Some(Self {
            chat_type: read_chat_type(read)?,
            sender_name: read.get_component(&CURRENT_MC_VERSION).ok()?,
            target_name: read_optional_component(read)?,
        })
    }

    fn write(&self, version: JavaMinecraftVersion, out: &mut Vec<u8>) -> Option<()> {
        let chat_type = registry::id_remap("chat_type", version, "chat")
            .map_or(self.chat_type, |remap| remap.get(self.chat_type));
        let chat_type = if ChatFormat::of(version) >= ChatFormat::V1_20_5 {
            chat_type + 1
        } else {
            chat_type
        };
        out.write_var_int(&VarInt(chat_type as i32)).ok()?;
        out.write_component_legacy(&self.sender_name, &version)
            .ok()?;
        write_optional_component(self.target_name.as_ref(), version, out)
    }

    /// `content` decorated like vanilla's chat type, as system chat for `version`.
    fn system_chat(
        self,
        content: TextComponent,
        version: JavaMinecraftVersion,
    ) -> Option<(i32, Vec<u8>)> {
        let name = registry::current_names("chat_type")
            .and_then(|names| names.get(self.chat_type as usize).copied())
            .unwrap_or("chat");
        let message = decorate(name, self.sender_name, self.target_name, content, version);
        system_chat_for_version(&message, false, version)
    }
}

fn write_optional_component(
    component: Option<&TextComponent>,
    version: JavaMinecraftVersion,
    out: &mut Vec<u8>,
) -> Option<()> {
    out.write_bool(component.is_some()).ok()?;
    if let Some(component) = component {
        out.write_component_legacy(component, &version).ok()?;
    }
    Some(())
}

/// The chat decoration of vanilla's chat type `name`; a datapack one shows as plain chat.
#[expect(
    deprecated,
    reason = "the keys are vanilla chat decorations the client resolves, not Pumpkin translations"
)]
fn decorate(
    name: &str,
    sender: TextComponent,
    target: Option<TextComponent>,
    content: TextComponent,
    version: JavaMinecraftVersion,
) -> TextComponent {
    let target = target.unwrap_or_else(|| TextComponent::text(""));
    match name {
        "say_command" => TextComponent::translate("chat.type.announcement", [sender, content]),
        "msg_command_incoming" => {
            TextComponent::translate("commands.message.display.incoming", [sender, content])
                .color_named(NamedColor::Gray)
                .italic()
        }
        "msg_command_outgoing" => {
            TextComponent::translate("commands.message.display.outgoing", [target, content])
                .color_named(NamedColor::Gray)
                .italic()
        }
        // Clients before 1.14 have no team messages, nor their texts
        "team_msg_command_incoming" | "team_msg_command_outgoing"
            if version < JavaMinecraftVersion::V_1_14 =>
        {
            let arrow = if name == "team_msg_command_outgoing" {
                "-> "
            } else {
                ""
            };
            TextComponent::text(arrow)
                .add_child(target)
                .add_child(TextComponent::text(" <"))
                .add_child(sender)
                .add_child(TextComponent::text("> "))
                .add_child(content)
        }
        "team_msg_command_incoming" => {
            TextComponent::translate("chat.type.team.text", [target, sender, content])
        }
        "team_msg_command_outgoing" => {
            TextComponent::translate("chat.type.team.sent", [target, sender, content])
        }
        // Core's own type: the message is already decorated and has no sender
        "raw" => content,
        "emote_command" => TextComponent::translate("chat.type.emote", [sender, content]),
        _ => TextComponent::translate("chat.type.text", [sender, content]),
    }
}

/// PLAYER_CHAT, as `(client packet id, payload)`.
pub fn player_chat_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<(i32, Vec<u8>)> {
    let read = &mut payload;
    let global_index = read.get_var_int().ok()?;
    // Sender UUID and index
    let start = *read;
    read.get_uuid().ok()?;
    read.get_var_int().ok()?;
    let sender_and_index = consumed(start, read);
    let signature = if read.get_bool().ok()? {
        Some(read.read_slice_borrowed(SIGNATURE_LEN).ok()?)
    } else {
        None
    };
    let message = read.get_str_borrowed().ok()?;
    // Timestamp, salt and the last seen signatures
    let start = *read;
    read.get_i64_be().ok()?;
    read.get_i64_be().ok()?;
    for _ in 0..read.get_var_int().ok()?.0 {
        if read.get_var_int().ok()?.0 == 0 {
            read.read_slice_borrowed(SIGNATURE_LEN).ok()?;
        }
    }
    let body_rest = consumed(start, read);
    let unsigned_content = read_optional_component(read)?;
    let filter = read_filter(read)?;
    let bound = Bound::read(read)?;

    let format = ChatFormat::of(version);
    if format == ChatFormat::System {
        let content = match filter {
            FilterType::PassThrough => {
                unsigned_content.unwrap_or_else(|| TextComponent::text(message.to_owned()))
            }
            FilterType::FullyFiltered => return None,
            FilterType::PartiallyFiltered(mask) => TextComponent::text(masked(message, &mask)),
        };
        return bound.system_chat(content, version);
    }
    let mut out = Vec::new();
    if format >= ChatFormat::V1_21_5 {
        out.write_var_int(&global_index).ok()?;
    }
    out.extend_from_slice(sender_and_index);
    out.write_bool(signature.is_some()).ok()?;
    if let Some(signature) = signature {
        out.extend_from_slice(signature);
    }
    out.write_string(message).ok()?;
    out.extend_from_slice(body_rest);
    write_optional_component(unsigned_content.as_ref(), version, &mut out)?;
    write_filter(&filter, version, &mut out)?;
    bound.write(version, &mut out)?;
    Some((ids::clientbound::play::PLAYER_CHAT.to_id(version), out))
}

/// DISGUISED_CHAT, as `(client packet id, payload)`.
pub fn disguised_chat_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<(i32, Vec<u8>)> {
    let content = payload.get_component(&CURRENT_MC_VERSION).ok()?;
    let bound = Bound::read(&mut payload)?;
    if ChatFormat::of(version) == ChatFormat::System {
        return bound.system_chat(content, version);
    }
    let mut out = Vec::new();
    out.write_component_legacy(&content, &version).ok()?;
    bound.write(version, &mut out)?;
    Some((ids::clientbound::play::DISGUISED_CHAT.to_id(version), out))
}

#[cfg(test)]
mod tests {
    use pumpkin_protocol::{
        ClientPacket,
        java::client::play::{CDisguisedChatMessage, CPlayerChatMessage, FilterType},
    };

    use super::*;

    const CHAT: VarInt = VarInt(1);

    fn player_chat(chat_type: VarInt, target: Option<&str>) -> Vec<u8> {
        filtered_chat(chat_type, target, FilterType::PassThrough)
    }

    fn filtered_chat(chat_type: VarInt, target: Option<&str>, filter: FilterType) -> Vec<u8> {
        let packet = CPlayerChatMessage::new(
            VarInt(0),
            uuid::Uuid::from_u128(7),
            VarInt(3),
            Some(vec![9; SIGNATURE_LEN].into_boxed_slice()),
            "hello".into(),
            1_000,
            42,
            Box::new([]),
            None,
            filter,
            chat_type,
            TextComponent::text("Steve"),
            target.map(|target| TextComponent::text(target.to_owned())),
        );
        let mut out = Vec::new();
        packet
            .write_packet_data(&mut out, &CURRENT_MC_VERSION)
            .unwrap();
        out
    }

    #[test]
    fn player_chat_drops_the_global_index_before_1_21_5() {
        let current = player_chat(CHAT, None);
        let version = JavaMinecraftVersion::V_1_21_4;
        let (id, out) = player_chat_from_current(&current, version).unwrap();
        assert_eq!(id, ids::clientbound::play::PLAYER_CHAT.to_id(version));
        // Global index 0 is one byte
        assert_eq!(out, current[1..]);
        // Same as 26.4 since 1.21.5
        let version = JavaMinecraftVersion::V_1_21_11;
        assert_eq!(
            player_chat_from_current(&current, version).unwrap().1,
            current
        );
    }

    #[test]
    fn chat_types_are_registry_ids_before_1_20_5() {
        let current = player_chat(CHAT, None);
        let (_, out) = player_chat_from_current(&current, JavaMinecraftVersion::V_1_20_3).unwrap();
        let (_, newer) =
            player_chat_from_current(&current, JavaMinecraftVersion::V_1_20_5).unwrap();
        // The chat type follows the filter mask; it is the only byte that differs
        let differs: Vec<_> = out
            .iter()
            .zip(&newer)
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .collect();
        assert_eq!(differs.len(), 1);
        let (_, (&id, &holder)) = differs[0];
        assert_eq!((id, holder), (0, 1));
    }

    #[test]
    fn older_clients_get_the_decorated_message() {
        let current = player_chat(CHAT, None);
        let version = JavaMinecraftVersion::V_1_18_2;
        let (id, out) = player_chat_from_current(&current, version).unwrap();
        assert_eq!(id, ids::clientbound::play::CHAT.to_id(version));
        let json = (&mut out.as_slice()).get_str_borrowed().unwrap().to_owned();
        assert!(json.contains("chat.type.text"), "{json}");
        assert!(json.contains("Steve") && json.contains("hello"), "{json}");
    }

    #[test]
    fn disguised_chat_keeps_its_packet_from_1_19_3() {
        let content = TextComponent::text("server says hi");
        let sender = TextComponent::text("Server");
        let packet = CDisguisedChatMessage::new(&content, CHAT, &sender, None);
        let mut current = Vec::new();
        packet
            .write_packet_data(&mut current, &CURRENT_MC_VERSION)
            .unwrap();

        let version = JavaMinecraftVersion::V_1_19_4;
        let (id, out) = disguised_chat_from_current(&current, version).unwrap();
        assert_eq!(id, ids::clientbound::play::DISGUISED_CHAT.to_id(version));
        let mut read = out.as_slice();
        let json = read.get_str_borrowed().unwrap();
        assert!(json.contains("server says hi"), "{json}");
        // Chat type id, not a holder
        assert_eq!(read.get_var_int().unwrap(), VarInt(0));

        let version = JavaMinecraftVersion::V_1_19_1;
        let (id, _) = disguised_chat_from_current(&current, version).unwrap();
        assert_eq!(id, ids::clientbound::play::SYSTEM_CHAT.to_id(version));
    }

    #[test]
    fn direct_messages_use_the_target_and_their_style() {
        let message = decorate(
            "msg_command_outgoing",
            TextComponent::text("Steve"),
            Some(TextComponent::text("Alex")),
            TextComponent::text("psst"),
            JavaMinecraftVersion::V_1_18_2,
        );
        let json = crate::legacy::text::to_json(&message, &JavaMinecraftVersion::V_1_18_2);
        assert!(json.contains("commands.message.display.outgoing"), "{json}");
        assert!(json.contains("Alex") && !json.contains("Steve"), "{json}");
        assert!(json.contains("italic"), "{json}");
    }
    #[test]
    fn filter_mask_is_a_long_array_before_26_3() {
        let mask = FilterType::PartiallyFiltered(BitSet::from_u64(0b110));
        let current = filtered_chat(CHAT, None, mask);
        // Partially filtered, then the mask
        let bytes = [2, 1, 0b110];
        let longs = [2, 1, 0, 0, 0, 0, 0, 0, 0, 0b110];
        let contains =
            |out: &[u8], needle: &[u8]| out.windows(needle.len()).any(|window| window == needle);
        for (version, mask) in [
            (JavaMinecraftVersion::V_26_3, &bytes[..]),
            (JavaMinecraftVersion::V_26_2, &longs[..]),
            (JavaMinecraftVersion::V_1_21_4, &longs[..]),
            (JavaMinecraftVersion::V_1_19_3, &longs[..]),
        ] {
            let (_, out) = player_chat_from_current(&current, version).unwrap();
            assert!(contains(&out, mask), "{version:?}");
        }
    }

    #[test]
    fn system_chat_respects_the_filter() {
        let version = JavaMinecraftVersion::V_1_18_2;
        let mask = FilterType::PartiallyFiltered(BitSet::from_u64(0b110));
        let (_, out) = player_chat_from_current(&filtered_chat(CHAT, None, mask), version).unwrap();
        let json = out.as_slice().get_str_borrowed().unwrap().to_owned();
        assert!(json.contains("h##lo") && !json.contains("hello"), "{json}");

        let current = filtered_chat(CHAT, None, FilterType::FullyFiltered);
        assert!(player_chat_from_current(&current, version).is_none());
    }

    #[test]
    fn raw_messages_stay_as_they_are() {
        let names = registry::current_names("chat_type").unwrap();
        let id = names.iter().position(|name| *name == "raw").unwrap();
        let chat_type = VarInt(id as i32 + 1);
        let content = TextComponent::text("<Steve> hi");
        let sender = TextComponent::text("");
        let packet = CDisguisedChatMessage::new(&content, chat_type, &sender, None);
        let mut current = Vec::new();
        packet
            .write_packet_data(&mut current, &CURRENT_MC_VERSION)
            .unwrap();

        let version = JavaMinecraftVersion::V_1_16_4;
        let (_, out) = disguised_chat_from_current(&current, version).unwrap();
        let json = out.as_slice().get_str_borrowed().unwrap().to_owned();
        assert!(json.contains("<Steve> hi"), "{json}");
        assert!(!json.contains("chat.type"), "{json}");

        // Clients that decorate themselves have the type; it is the last one
        for &version in crate::legacy::KNOWN_VERSIONS {
            if version >= JavaMinecraftVersion::V_1_19_3
                && let Some(remap) = registry::id_remap("chat_type", version, "chat")
            {
                assert_eq!(remap.get(id as u32), remap.client_len - 1, "{version}");
            }
        }
    }

    #[test]
    fn team_messages_are_spelled_out_before_1_14() {
        let names = registry::current_names("chat_type").unwrap();
        let id = names
            .iter()
            .position(|name| *name == "team_msg_command_outgoing")
            .unwrap();
        let current = player_chat(VarInt(id as i32 + 1), Some("Red"));
        let json = |version| {
            let (_, out) = player_chat_from_current(&current, version).unwrap();
            out.as_slice().get_str_borrowed().unwrap().to_owned()
        };
        assert!(json(JavaMinecraftVersion::V_1_14).contains("chat.type.team.sent"));
        let old = json(JavaMinecraftVersion::V_1_12_2);
        assert!(old.contains("-> ") && !old.contains("chat.type"), "{old}");
        assert!(
            old.contains("Red") && old.contains("Steve") && old.contains("hello"),
            "{old}"
        );
    }
}
