//! Clientbound text components, chat, scoreboard, and scalar layout shifts.

use pumpkin_data::packet::CURRENT_MC_VERSION;
use pumpkin_protocol::{
    ClientPacket, ServerPacket, VarInt,
    java::client::play::{
        CChangeDifficulty, CDisplayObjective, CHeadRot, CKeepAlive, COpenSignEditor,
        CSetEntityLink, CSetExperience, CSetHealth, CSetSelectedSlot, CTakeItemEntity,
        CUnloadChunk,
    },
    ser::{NetworkReadExt, NetworkReadSliceExt, NetworkWriteExt},
};
use pumpkin_util::{text::TextComponent, version::JavaMinecraftVersion};

use crate::legacy::{LegacyWriteExt, ids};
use crate::translate::nbt::split_network_nbt;

fn reencode<'a, P: ServerPacket<'a> + ClientPacket>(
    mut payload: &'a [u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let packet = P::read(&mut payload, &CURRENT_MC_VERSION).ok()?;
    let mut out = Vec::new();
    packet.write_packet_data(&mut out, &version).ok()?;
    Some(out)
}

fn truncate_chars(s: &str, max_chars: usize) -> &str {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

/// Single `TextComponent` packet (`DISCONNECT`, `SET_ACTION_BAR_TEXT`, `SET_TITLE_TEXT`, `SET_SUBTITLE_TEXT`).
pub fn component_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let comp = payload.get_component(&CURRENT_MC_VERSION).ok()?;
    let mut out = Vec::new();
    out.write_component_legacy(&comp, &version).ok()?;
    Some(out)
}

/// `TAB_LIST`: header and footer `TextComponent`s.
pub fn tab_list_from_current(mut payload: &[u8], version: JavaMinecraftVersion) -> Option<Vec<u8>> {
    let header = payload.get_component(&CURRENT_MC_VERSION).ok()?;
    let footer = payload.get_component(&CURRENT_MC_VERSION).ok()?;
    let mut out = Vec::new();
    out.write_component_legacy(&header, &version).ok()?;
    out.write_component_legacy(&footer, &version).ok()?;
    Some(out)
}

/// `SYSTEM_CHAT` (1.19+) / `CHAT` (1.7 - 1.18.2).
pub fn system_chat_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<(i32, Vec<u8>)> {
    let content = payload.get_component(&CURRENT_MC_VERSION).ok()?;
    let overlay = payload.get_bool().ok()?;
    system_chat_for_version(&content, overlay, version)
}

/// `content` as the client's `SYSTEM_CHAT` or `CHAT`, as `(client packet id, payload)`.
pub fn system_chat_for_version(
    content: &TextComponent,
    overlay: bool,
    version: JavaMinecraftVersion,
) -> Option<(i32, Vec<u8>)> {
    if version <= JavaMinecraftVersion::V_1_7_6 && overlay {
        return None;
    }

    let packet_id = if version >= JavaMinecraftVersion::V_1_19 {
        ids::clientbound::play::SYSTEM_CHAT.to_id(version)
    } else {
        ids::clientbound::play::CHAT.to_id(version)
    };
    if packet_id == -1 {
        return None;
    }

    let mut out = Vec::new();
    out.write_component_legacy(content, &version).ok()?;
    if version >= JavaMinecraftVersion::V_1_19_1 {
        out.write_bool(overlay).ok()?;
    } else if version >= JavaMinecraftVersion::V_1_19 {
        out.write_var_int(&VarInt(if overlay { 2 } else { 1 }))
            .ok()?;
    } else if version >= JavaMinecraftVersion::V_1_16 {
        out.write_u8(if overlay { 2 } else { 1 }).ok()?;
        out.write_uuid(&uuid::Uuid::nil()).ok()?;
    } else if version >= JavaMinecraftVersion::V_1_8 {
        out.write_u8(if overlay { 2 } else { 1 }).ok()?;
    }
    Some((packet_id, out))
}

/// `SERVER_DATA` (1.19+).
pub fn server_data_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let motd = payload.get_component(&CURRENT_MC_VERSION).ok()?;
    let _has_icon = payload.get_bool().ok()?;
    let mut out = Vec::new();
    if version >= JavaMinecraftVersion::V_1_20_5 {
        out.write_component_legacy(&motd, &version).ok()?;
        out.write_bool(false).ok()?;
    } else if version >= JavaMinecraftVersion::V_1_19_4 {
        out.write_component_legacy(&motd, &version).ok()?;
        out.write_bool(false).ok()?;
        out.write_bool(false).ok()?;
    } else {
        out.write_bool(true).ok()?;
        out.write_component_legacy(&motd, &version).ok()?;
        out.write_bool(false).ok()?;
        if version < JavaMinecraftVersion::V_1_19_3 {
            out.write_bool(false).ok()?;
        }
        if version >= JavaMinecraftVersion::V_1_19_1 {
            out.write_bool(false).ok()?;
        }
    }
    Some(out)
}

pub fn change_difficulty_from_current(
    payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    reencode::<CChangeDifficulty>(payload, version)
}

pub fn keep_alive_from_current(payload: &[u8], version: JavaMinecraftVersion) -> Option<Vec<u8>> {
    reencode::<CKeepAlive>(payload, version)
}

pub fn set_held_slot_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let slot = payload.get_var_int().ok()?.0 as i8;
    let mut out = Vec::new();
    CSetSelectedSlot::new(slot)
        .write_packet_data(&mut out, &version)
        .ok()?;
    Some(out)
}

pub fn forget_level_chunk_from_current(
    payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    reencode::<CUnloadChunk>(payload, version)
}

pub fn set_health_from_current(payload: &[u8], version: JavaMinecraftVersion) -> Option<Vec<u8>> {
    reencode::<CSetHealth>(payload, version)
}

pub fn set_experience_from_current(
    payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    reencode::<CSetExperience>(payload, version)
}

pub fn rotate_head_from_current(payload: &[u8], version: JavaMinecraftVersion) -> Option<Vec<u8>> {
    reencode::<CHeadRot>(payload, version)
}

pub fn take_item_entity_from_current(
    payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    reencode::<CTakeItemEntity>(payload, version)
}

pub fn set_entity_link_from_current(
    payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    reencode::<CSetEntityLink>(payload, version)
}

pub fn display_objective_from_current(
    payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    reencode::<CDisplayObjective>(payload, version)
}

pub fn open_sign_editor_from_current(
    payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    reencode::<COpenSignEditor>(payload, version)
}

/// An optional number format, in the layout it has had since 1.20.3.
fn number_format_from_current(
    read: &mut &[u8],
    version: JavaMinecraftVersion,
    out: &mut Vec<u8>,
) -> Option<()> {
    const BLANK: i32 = 0;
    const STYLED: i32 = 1;
    const FIXED: i32 = 2;

    let present = read.get_bool().ok()?;
    out.write_bool(present).ok()?;
    if !present {
        return Some(());
    }
    let format = read.get_var_int().ok()?;
    out.write_var_int(&format).ok()?;
    match format.0 {
        BLANK => Some(()),
        // Clients skip the style keys they do not know
        STYLED => {
            out.extend_from_slice(split_network_nbt(read)?);
            Some(())
        }
        FIXED => {
            let text = read.get_component(&CURRENT_MC_VERSION).ok()?;
            out.write_component_legacy(&text, &version).ok()
        }
        _ => None,
    }
}

pub fn set_objective_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let name = payload.get_str_borrowed().ok()?;
    let mode = payload.get_u8().ok()?;
    let mut out = Vec::new();
    let max_name = if version >= JavaMinecraftVersion::V_1_18 {
        32767
    } else {
        16
    };
    out.write_string(truncate_chars(name, max_name)).ok()?;
    if version <= JavaMinecraftVersion::V_1_7_6 {
        // 1.7 writes value before mode byte!
        let display = if mode == 0 || mode == 2 {
            payload
                .get_component(&CURRENT_MC_VERSION)
                .ok()?
                .to_pretty_console()
        } else {
            String::new()
        };
        out.write_string(truncate_chars(&display, 32)).ok()?;
        out.write_u8(mode).ok()?;
        return Some(out);
    }
    out.write_u8(mode).ok()?;
    if mode == 0 || mode == 2 {
        let display = payload.get_component(&CURRENT_MC_VERSION).ok()?;
        let render_type = payload.get_var_int().ok()?;
        if version < JavaMinecraftVersion::V_1_13 {
            let text = display.to_pretty_console();
            out.write_string(truncate_chars(&text, 32)).ok()?;
            let render_str = if render_type.0 == 1 {
                "hearts"
            } else {
                "integer"
            };
            out.write_string(render_str).ok()?;
        } else {
            out.write_component_legacy(&display, &version).ok()?;
            out.write_var_int(&render_type).ok()?;
            if version >= JavaMinecraftVersion::V_1_20_3 {
                number_format_from_current(&mut payload, version, &mut out)?;
            }
        }
    }
    Some(out)
}

pub fn set_score_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let entity_name = payload.get_str_borrowed().ok()?;
    let objective_name = payload.get_str_borrowed().ok()?;
    let value = payload.get_var_int().ok()?;
    let display_name = payload
        .get_option(|r| r.get_component(&CURRENT_MC_VERSION))
        .ok()?;
    let mut out = Vec::new();
    if version >= JavaMinecraftVersion::V_1_20_3 {
        out.write_string(entity_name).ok()?;
        out.write_string(objective_name).ok()?;
        out.write_var_int(&value).ok()?;
        out.write_option(&display_name, |w, comp| {
            w.write_component_legacy(comp, &version)
        })
        .ok()?;
        number_format_from_current(&mut payload, version, &mut out)?;
    } else if version <= JavaMinecraftVersion::V_1_7_6 {
        out.write_string(truncate_chars(entity_name, 16)).ok()?;
        out.write_u8(0).ok()?;
        out.write_string(truncate_chars(objective_name, 16)).ok()?;
        out.write_i32_be(value.0).ok()?;
    } else {
        let max_ent = if version >= JavaMinecraftVersion::V_1_18 {
            32767
        } else {
            40
        };
        let max_obj = if version >= JavaMinecraftVersion::V_1_18 {
            32767
        } else {
            16
        };
        out.write_string(truncate_chars(entity_name, max_ent))
            .ok()?;
        out.write_u8(0).ok()?;
        out.write_string(truncate_chars(objective_name, max_obj))
            .ok()?;
        out.write_var_int(&value).ok()?;
    }
    Some(out)
}

pub fn block_event_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let location = payload.get_block_pos(&CURRENT_MC_VERSION).ok()?;
    if version < JavaMinecraftVersion::V_1_18 && !(0..256).contains(&location.0.y) {
        return None;
    }
    let action_id = payload.get_u8().ok()?;
    let action_parameter = payload.get_u8().ok()?;
    let block = u32::try_from(payload.get_var_int().ok()?.0).ok()?;
    let mut out = Vec::new();
    if version <= JavaMinecraftVersion::V_1_7_6 {
        out.write_i32_be(location.0.x).ok()?;
        out.write_i16_be(location.0.y as i16).ok()?;
        out.write_i32_be(location.0.z).ok()?;
    } else {
        out.write_block_pos_legacy(&location, &version).ok()?;
    }
    out.write_u8(action_id).ok()?;
    out.write_u8(action_parameter).ok()?;
    // The client acts on the block in its world, but fails on an id it doesn't know
    out.write_var_int(&VarInt(super::tags::block_id(block, version) as i32))
        .ok()?;
    Some(out)
}

pub fn block_destruction_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let entity_id = payload.get_var_int().ok()?;
    let location = payload.get_block_pos(&CURRENT_MC_VERSION).ok()?;
    let stage = payload.get_i8().ok()?;
    let mut out = Vec::new();
    out.write_var_int(&entity_id).ok()?;
    if version <= JavaMinecraftVersion::V_1_7_6 {
        out.write_i32_be(location.0.x).ok()?;
        out.write_i32_be(location.0.y).ok()?;
        out.write_i32_be(location.0.z).ok()?;
    } else {
        out.write_block_pos_legacy(&location, &version).ok()?;
    }
    out.write_i8(stage).ok()?;
    Some(out)
}

pub fn level_event_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let event = payload.get_i32_be().ok()?;
    let location = payload.get_block_pos(&CURRENT_MC_VERSION).ok()?;
    let mut data = payload.get_i32_be().ok()?;
    let disable_relative_volume = payload.get_bool().ok()?;
    if event == 2001 && data >= 0 {
        let remapped = super::block::remap_state(data as u32, version);
        data = if version <= JavaMinecraftVersion::V_1_7_6 {
            ((remapped >> 4) | ((remapped & 0xF) << 12)) as i32
        } else {
            remapped as i32
        };
    }
    let mut out = Vec::new();
    out.write_i32_be(event).ok()?;
    if version <= JavaMinecraftVersion::V_1_7_6 {
        if !(0..256).contains(&location.0.y) {
            return None;
        }
        out.write_i32_be(location.0.x).ok()?;
        out.write_u8(location.0.y as u8).ok()?;
        out.write_i32_be(location.0.z).ok()?;
    } else {
        out.write_block_pos_legacy(&location, &version).ok()?;
    }
    out.write_i32_be(data).ok()?;
    out.write_bool(disable_relative_volume).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use pumpkin_protocol::{
        NumberFormat,
        java::client::play::{CUpdateObjectives, CUpdateScore, Mode, RenderType},
    };

    use super::*;

    fn written(packet: &impl ClientPacket, version: JavaMinecraftVersion) -> Vec<u8> {
        let mut out = Vec::new();
        packet.write_packet_data(&mut out, &version).unwrap();
        out
    }

    fn score(format: Option<NumberFormat>) -> CUpdateScore {
        CUpdateScore::new("Alex".into(), "kills".into(), VarInt(42), None, format)
    }

    fn objective(format: Option<NumberFormat>) -> CUpdateObjectives {
        CUpdateObjectives::new(
            "kills".into(),
            Mode::Add,
            TextComponent::text("Kills"),
            RenderType::Integer,
            format,
        )
    }

    fn formats() -> [Option<NumberFormat>; 3] {
        [
            None,
            Some(NumberFormat::Blank),
            Some(NumberFormat::Fixed(TextComponent::text("n"))),
        ]
    }

    #[test]
    fn block_events_name_the_clients_block() {
        use pumpkin_data::Block;
        use pumpkin_util::math::position::BlockPos;

        let block = |block: &Block, version| {
            let mut current = Vec::new();
            current
                .write_i64_be(BlockPos::new(1, 64, 2).as_long())
                .unwrap();
            current.write_u8(1).unwrap();
            current.write_u8(1).unwrap();
            current
                .write_var_int(&VarInt(i32::from(block.id.as_u16())))
                .unwrap();
            let out = block_event_from_current(&current, version).unwrap();
            (&out[10..]).get_var_int().unwrap().0
        };
        // Numeric ids before 1.13
        assert_eq!(block(&Block::CHEST, JavaMinecraftVersion::V_1_12_2), 54);
        // Registry reports of the 1.16.5 and 1.21.1 servers
        assert_eq!(block(&Block::CHEST, JavaMinecraftVersion::V_1_16_4), 147);
        assert_eq!(block(&Block::CHEST, JavaMinecraftVersion::V_1_21), 177);
        // Shown as a chest to clients without copper chests
        assert_eq!(
            block(&Block::COPPER_CHEST, JavaMinecraftVersion::V_1_21),
            177
        );
    }

    #[test]
    fn number_formats_reach_clients_since_1_20_3() {
        for version in [
            JavaMinecraftVersion::V_1_20_3,
            JavaMinecraftVersion::V_1_21_4,
            JavaMinecraftVersion::V_26_3,
        ] {
            for format in formats() {
                let packet = score(format);
                assert_eq!(
                    set_score_from_current(&written(&packet, CURRENT_MC_VERSION), version),
                    Some(written(&packet, version)),
                    "{version:?}"
                );
            }
            for format in formats() {
                let packet = objective(format);
                assert_eq!(
                    set_objective_from_current(&written(&packet, CURRENT_MC_VERSION), version),
                    Some(written(&packet, version)),
                    "{version:?}"
                );
            }
        }
    }

    #[test]
    fn number_formats_are_left_out_before_1_20_3() {
        let version = JavaMinecraftVersion::V_1_20_2;
        let scores = formats().map(|format| {
            set_score_from_current(&written(&score(format), CURRENT_MC_VERSION), version).unwrap()
        });
        assert_eq!(scores[1], scores[0]);
        assert_eq!(scores[2], scores[0]);
        let objectives = formats().map(|format| {
            set_objective_from_current(&written(&objective(format), CURRENT_MC_VERSION), version)
                .unwrap()
        });
        assert_eq!(objectives[1], objectives[0]);
        assert_eq!(objectives[2], objectives[0]);
    }

    #[test]
    fn styled_number_format_keeps_its_style() {
        // The score without a format, then one styled `{bold: 1b}`
        let mut current = written(&score(None), CURRENT_MC_VERSION);
        assert_eq!(current.pop(), Some(0));
        current.extend_from_slice(&[1, 1, 10, 1, 0, 4, b'b', b'o', b'l', b'd', 1, 0]);
        assert_eq!(
            set_score_from_current(&current, JavaMinecraftVersion::V_1_20_3),
            Some(current)
        );
    }
}
