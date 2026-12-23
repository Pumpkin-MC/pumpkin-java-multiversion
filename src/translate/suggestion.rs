//! Command suggestions: COMMAND_SUGGESTION and COMMAND_SUGGESTIONS.

use pumpkin_protocol::{
    VarInt,
    ser::{NetworkReadExt, NetworkReadSliceExt, NetworkWriteExt},
};
use pumpkin_util::version::JavaMinecraftVersion;

use crate::legacy::{LegacyWriteExt, ids::serverbound::play};

eras! {
    enum SuggestionsFormat {
        /// Only the texts, which replace the whole last word.
        Words = V_1_7_2,
        /// Request id, replaced range and tooltips.
        V1_13 = V_1_13,
    }
}

/// Request ids for clients before 1.13, which have none. Core sends them back.
const COMMAND: VarInt = VarInt(0);
/// A command block's command without the leading slash.
const BARE_COMMAND: VarInt = VarInt(1);

/// COMMAND_SUGGESTION before 1.13. `None` for chat, where core would suggest commands.
/// `chat_word` reads those.
pub fn request_to_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<(i32, Vec<u8>)> {
    let command = payload.get_str_borrowed().ok()?;
    let from_command_block = version >= JavaMinecraftVersion::V_1_9 && payload.get_bool().ok()?;
    let mut out = Vec::new();
    if command.starts_with('/') {
        out.write_var_int(&COMMAND).ok()?;
        out.write_string(command).ok()?;
    } else if from_command_block {
        out.write_var_int(&BARE_COMMAND).ok()?;
        out.write_string(&format!("/{command}")).ok()?;
    } else {
        return None;
    }
    Some((play::COMMAND_SUGGESTION.current(), out))
}

/// The word a client before 1.13 completes in chat, where the server suggests player names.
/// Newer clients do so themselves.
pub fn chat_word(mut payload: &[u8], version: JavaMinecraftVersion) -> Option<&str> {
    let text = payload.get_str_borrowed().ok()?;
    let from_command_block = version >= JavaMinecraftVersion::V_1_9 && payload.get_bool().ok()?;
    if text.starts_with('/') || from_command_block {
        return None;
    }
    text.rsplit(' ').next()
}

/// COMMAND_SUGGESTIONS before 1.13 with the names that complete a word in chat.
pub fn names_response(word: &str, names: impl Iterator<Item = String>) -> Option<Vec<u8>> {
    let word = word.to_lowercase();
    let names: Vec<String> = names
        .filter(|name| name.to_lowercase().starts_with(&word))
        .collect();
    let mut out = Vec::new();
    out.write_var_int(&VarInt(i32::try_from(names.len()).ok()?))
        .ok()?;
    for name in &names {
        out.write_string(name).ok()?;
    }
    Some(out)
}

/// COMMAND_SUGGESTIONS: request id, start, length, then texts with an optional tooltip.
pub fn suggestions_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let words = SuggestionsFormat::of(version) == SuggestionsFormat::Words;
    let id = payload.get_var_int().ok()?;
    let start = payload.get_var_int().ok()?;
    let length = payload.get_var_int().ok()?;
    let count = payload.get_var_int().ok()?;
    // The slash is part of the word
    let slash = if start.0 == 1 && id == COMMAND {
        "/"
    } else {
        ""
    };

    let mut out = Vec::with_capacity(payload.len());
    if !words {
        out.write_var_int(&id).ok()?;
        out.write_var_int(&start).ok()?;
        out.write_var_int(&length).ok()?;
    }
    out.write_var_int(&count).ok()?;
    for _ in 0..count.0 {
        let suggestion = payload.get_str_borrowed().ok()?;
        let tooltip = if payload.get_bool().ok()? {
            let current = &pumpkin_data::packet::CURRENT_MC_VERSION;
            Some(payload.get_component(current).ok()?)
        } else {
            None
        };
        if words {
            out.write_string(&format!("{slash}{suggestion}")).ok()?;
            continue;
        }
        out.write_string(suggestion).ok()?;
        out.write_bool(tooltip.is_some()).ok()?;
        if let Some(tooltip) = tooltip {
            out.write_component_legacy(&tooltip, &version).ok()?;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use pumpkin_data::packet::CURRENT_MC_VERSION;
    use pumpkin_protocol::{
        ClientPacket,
        java::client::play::{CCommandSuggestions, CommandSuggestion},
    };
    use pumpkin_util::text::TextComponent;

    use super::*;

    fn response(id: i32, start: i32, version: JavaMinecraftVersion) -> Vec<u8> {
        let mut current = Vec::new();
        CCommandSuggestions::new(
            VarInt(id),
            VarInt(start),
            VarInt(2),
            Box::new([CommandSuggestion::new(
                "give".into(),
                Some(TextComponent::text("tip")),
            )]),
        )
        .write_packet_data(&mut current, &CURRENT_MC_VERSION)
        .unwrap();
        suggestions_from_current(&current, version).unwrap()
    }

    #[test]
    fn older_clients_get_whole_words() {
        for version in [
            JavaMinecraftVersion::V_1_7_6,
            JavaMinecraftVersion::V_1_8,
            JavaMinecraftVersion::V_1_12_2,
        ] {
            assert_eq!(response(0, 1, version), b"\x01\x05/give");
            assert_eq!(response(0, 6, version), b"\x01\x04give");
            // From a command block without a slash
            assert_eq!(response(1, 1, version), b"\x01\x04give");
        }
    }

    #[test]
    fn tooltips_are_json_before_1_20_3() {
        let out = response(7, 1, JavaMinecraftVersion::V_1_16_4);
        assert_eq!(out[..10], *b"\x07\x01\x02\x01\x04give\x01");
        let tooltip = String::from_utf8(out[11..].to_vec()).unwrap();
        assert!(
            tooltip.contains("tip") && tooltip.starts_with(['"', '{']),
            "{tooltip}"
        );
    }

    #[test]
    fn requests_before_1_13() {
        let id = play::COMMAND_SUGGESTION.current();
        let v1_8 = JavaMinecraftVersion::V_1_8;
        let v1_9 = JavaMinecraftVersion::V_1_9;
        assert_eq!(
            request_to_current(b"\x03/gi\0", v1_8),
            Some((id, b"\x00\x03/gi".to_vec()))
        );
        assert_eq!(request_to_current(b"\x02gi\0", v1_8), None);
        assert_eq!(request_to_current(b"\x02gi\0\0", v1_9), None);
        assert_eq!(
            request_to_current(b"\x02gi\x01\0", v1_9),
            Some((id, b"\x01\x03/gi".to_vec()))
        );
    }

    #[test]
    fn chat_completes_the_last_word() {
        let v1_8 = JavaMinecraftVersion::V_1_8;
        let v1_12 = JavaMinecraftVersion::V_1_12_2;
        assert_eq!(chat_word(b"\x05hi al\0", v1_8), Some("al"));
        assert_eq!(chat_word(b"\x03hi \0\0", v1_12), Some(""));
        assert_eq!(
            chat_word(b"\x02al", JavaMinecraftVersion::V_1_7_6),
            Some("al")
        );
        assert_eq!(chat_word(b"\x03/gi\0", v1_8), None);
        assert_eq!(chat_word(b"\x02gi\x01\0", v1_12), None);
    }

    #[test]
    fn chat_gets_matching_names() {
        let names = || ["Alex", "Steve", "alice"].map(String::from).into_iter();
        assert_eq!(
            names_response("AL", names()).unwrap(),
            b"\x02\x04Alex\x05alice"
        );
        assert_eq!(names_response("bob", names()).unwrap(), b"\0");
        assert_eq!(names_response("", names()).unwrap()[0], 3);
    }
}
