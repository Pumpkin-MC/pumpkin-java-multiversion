//! COMMANDS.

use pumpkin_protocol::{
    VarInt,
    java::client::play::StringProtoArgBehavior,
    ser::{NetworkReadExt, NetworkReadSliceExt, NetworkWriteExt},
};
use pumpkin_util::version::JavaMinecraftVersion;

use crate::remap::argument_type_id_remap::remap_argument_type_id_for_version;
use crate::translate::registry::client_lacks_registry;

const FLAG_ARGUMENT: u8 = 2;
const FLAG_HAS_REDIRECT: u8 = 8;
const FLAG_HAS_SUGGESTION_TYPE: u8 = 16;
/// New in 1.21.6.
const FLAG_IS_RESTRICTED: u8 = 32;
/// `brigadier:string`, the fallback of argument types the client lacks.
const STRING_ID: u32 = 5;

eras! {
    pub enum CommandsFormat {
        // TODO: argument types are identifiers before 1.19; the tree is dropped until then
        Identifiers = V_1_7_2,
        /// Argument type ids.
        V1_19 = V_1_19,
        /// Time arguments carry a minimum.
        V1_19_4 = V_1_19_4,
        /// Restricted flag.
        V1_21_6 = V_1_21_6,
    }
}

/// Properties following a 26.4 argument type id.
enum Properties {
    None,
    /// Flags, then a min and max of the given size.
    Range(usize),
    /// Entity selector flags.
    Byte,
    /// Score holder: allows multiple, a flag byte before 26.4.
    Bool,
    /// Vec2 and vec3: centre correction, new in 26.4.
    CenterCorrect,
    /// Time: flags and an int min and max; only the min before 26.4.
    Time,
    /// Registry id. `lookup`: the client resolves the registry when building the node.
    Registry {
        lookup: bool,
    },
    /// Loot and context arguments: a context key set, new in 26.4.
    Context,
}

fn properties(id: i32) -> Properties {
    use pumpkin_data::command_registry::argument_type as t;
    match id {
        t::FLOAT | t::INTEGER => Properties::Range(4),
        t::DOUBLE | t::LONG => Properties::Range(8),
        t::ENTITY => Properties::Byte,
        t::SCORE_HOLDER => Properties::Bool,
        t::VEC2 | t::VEC3 => Properties::CenterCorrect,
        t::TIME => Properties::Time,
        t::RESOURCE | t::RESOURCE_OR_TAG => Properties::Registry { lookup: true },
        t::RESOURCE_SELECTOR => Properties::Registry { lookup: false },
        t::LOOT_TABLE
        | t::LOOT_PREDICATE
        | t::LOOT_MODIFIER
        | t::CONTEXT_FLOAT_PROVIDER
        | t::CONTEXT_INT_PROVIDER
        | t::SLOT_SOURCE => Properties::Context,
        _ => Properties::None,
    }
}

/// The string kinds are argument types of their own since 26.4, a property of
/// `brigadier:string` before.
fn string_behavior(id: i32) -> Option<StringProtoArgBehavior> {
    use pumpkin_data::command_registry::argument_type as t;
    match id {
        t::WORD => Some(StringProtoArgBehavior::SingleWord),
        t::QUOTED_STRING => Some(StringProtoArgBehavior::QuotablePhrase),
        t::GREEDY_STRING => Some(StringProtoArgBehavior::GreedyPhrase),
        _ => None,
    }
}

/// A suggestion provider's name; a registry id since 26.4.
fn suggestion_name(id: i32) -> &'static str {
    use pumpkin_data::command_registry::suggestion_type as t;
    match id {
        t::AVAILABLE_SOUNDS => "minecraft:available_sounds",
        t::SUMMONABLE_ENTITIES => "minecraft:summonable_entities",
        _ => "minecraft:ask_server",
    }
}

/// Copies or drops an argument's properties. `write` is false when the argument became a string.
fn copy_properties(
    read: &mut &[u8],
    out: &mut Vec<u8>,
    properties: &Properties,
    write: bool,
    format: CommandsFormat,
) -> Option<()> {
    let mut sink = Vec::new();
    let target = if write { out } else { &mut sink };
    match properties {
        Properties::None => {}
        Properties::Range(size) => {
            let flags = read.get_u8().ok()?;
            target.write_u8(flags).ok()?;
            let count = usize::from(flags & 1) + usize::from((flags >> 1) & 1);
            target
                .write_slice(read.read_slice_borrowed(count * size).ok()?)
                .ok()?;
        }
        Properties::Byte => target.write_u8(read.get_u8().ok()?).ok()?,
        Properties::Bool => target.write_u8(u8::from(read.get_bool().ok()?)).ok()?,
        Properties::CenterCorrect => {
            read.get_bool().ok()?;
        }
        Properties::Time => {
            let flags = read.get_u8().ok()?;
            let min = if flags & 1 != 0 {
                read.get_i32_be().ok()?
            } else {
                0
            };
            if flags & 2 != 0 {
                read.get_i32_be().ok()?;
            }
            if format >= CommandsFormat::V1_19_4 {
                target.write_i32_be(min).ok()?;
            }
        }
        Properties::Registry { .. } => target.write_string(read.get_str_borrowed().ok()?).ok()?,
        Properties::Context => {
            read.get_var_int().ok()?;
        }
    }
    Some(())
}

/// COMMANDS: argument type ids as the client's. Types the client lacks become quotable strings
/// (ViaVersion `CommandRewriter`), as do registry lookups of registries the client lacks.
pub fn commands_from_current(mut payload: &[u8], version: JavaMinecraftVersion) -> Option<Vec<u8>> {
    let format = CommandsFormat::of(version);
    if format == CommandsFormat::Identifiers {
        return None;
    }
    let mut out = Vec::new();
    let count = payload.get_var_int().ok()?;
    out.write_var_int(&count).ok()?;
    for _ in 0..count.0 {
        let mut flags = payload.get_u8().ok()?;
        if format < CommandsFormat::V1_21_6 {
            flags &= !FLAG_IS_RESTRICTED;
        }
        out.write_u8(flags).ok()?;
        let children = payload.get_list(|read| read.get_var_int()).ok()?;
        out.write_list(&children, |out, child| out.write_var_int(child))
            .ok()?;
        if flags & FLAG_HAS_REDIRECT != 0 {
            out.write_var_int(&payload.get_var_int().ok()?).ok()?;
        }
        if flags & 3 != 0 {
            out.write_string(payload.get_str_borrowed().ok()?).ok()?;
        }
        if flags & 3 == FLAG_ARGUMENT {
            let id = payload.get_var_int().ok()?.0;
            let properties = properties(id);
            let behavior = string_behavior(id);
            let mut client_id = remap_argument_type_id_for_version(id as u32, version);
            if let Properties::Registry { lookup: true } = properties {
                let registry = (&mut &*payload).get_str_borrowed().ok()?;
                if client_lacks_registry(registry, version) {
                    client_id = STRING_ID;
                }
            }
            let replaced = client_id == STRING_ID && behavior.is_none();
            out.write_var_int(&VarInt(client_id as i32)).ok()?;
            copy_properties(&mut payload, &mut out, &properties, !replaced, format)?;
            if client_id == STRING_ID {
                let behavior = behavior.unwrap_or(StringProtoArgBehavior::QuotablePhrase);
                out.write_var_int(&VarInt(behavior as i32)).ok()?;
            }
        }
        if flags & FLAG_HAS_SUGGESTION_TYPE != 0 {
            let suggestion = payload.get_var_int().ok()?;
            out.write_string(suggestion_name(suggestion.0)).ok()?;
        }
    }
    out.write_var_int(&payload.get_var_int().ok()?).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use crate::reference::ReferenceWrite;

    use pumpkin_protocol::{
        ClientPacket,
        java::client::play::{
            ArgumentType, CCommands, ProtoNode, ProtoNodeType, SuggestionProviders,
        },
    };
    use pumpkin_util::identifier::Identifier;

    use super::*;

    #[test]
    fn stable_argument_types_match_a_direct_1_21_5_encode() {
        let nodes = || {
            vec![
                ProtoNode {
                    children: vec![VarInt(1)].into_boxed_slice(),
                    node_type: ProtoNodeType::Root,
                },
                ProtoNode {
                    children: vec![VarInt(2)].into_boxed_slice(),
                    node_type: ProtoNodeType::Literal {
                        name: "give",
                        is_executable: false,
                        redirect_target: None,
                        restricted: true,
                    },
                },
                ProtoNode {
                    children: Box::new([]),
                    node_type: ProtoNodeType::Argument {
                        name: "count",
                        is_executable: true,
                        redirect_target: None,
                        parser: ArgumentType::Integer {
                            min: Some(1),
                            max: None,
                        },
                        override_suggestion_type: None,
                        restricted: false,
                    },
                },
            ]
            .into_boxed_slice()
        };
        let mut current = Vec::new();
        CCommands::new(nodes(), VarInt(0))
            .write_packet_data(&mut current, &pumpkin_data::packet::CURRENT_MC_VERSION)
            .unwrap();
        let version = JavaMinecraftVersion::V_1_21_5;
        let mut expected = Vec::new();
        CCommands::new(nodes(), VarInt(0))
            .write_legacy(&mut expected, &version)
            .unwrap();
        assert_eq!(commands_from_current(&current, version), Some(expected));
    }

    fn resource_tree(registry: &'static str) -> Vec<u8> {
        let nodes = vec![
            ProtoNode {
                children: vec![VarInt(1)].into_boxed_slice(),
                node_type: ProtoNodeType::Root,
            },
            ProtoNode {
                children: Box::new([]),
                node_type: ProtoNodeType::Argument {
                    name: "id",
                    is_executable: true,
                    redirect_target: None,
                    parser: ArgumentType::Resource {
                        identifier: Identifier::vanilla_static(registry),
                    },
                    override_suggestion_type: None,
                    restricted: false,
                },
            },
        ]
        .into_boxed_slice();
        let mut current = Vec::new();
        CCommands::new(nodes, VarInt(0))
            .write_packet_data(&mut current, &pumpkin_data::packet::CURRENT_MC_VERSION)
            .unwrap();
        current
    }

    fn sends_registry(registry: &'static str, version: JavaMinecraftVersion) -> bool {
        let out = commands_from_current(&resource_tree(registry), version).unwrap();
        let id = format!("minecraft:{registry}");
        out.windows(id.len()).any(|w| w == id.as_bytes())
    }

    #[test]
    fn registry_lookups_the_client_lacks_become_strings() {
        assert!(!sends_registry(
            "world_clock",
            JavaMinecraftVersion::V_1_21_11
        ));
        assert!(sends_registry("world_clock", JavaMinecraftVersion::V_26_1));
        assert!(!sends_registry(
            "damage_type",
            JavaMinecraftVersion::V_1_19_3
        ));
        assert!(sends_registry(
            "damage_type",
            JavaMinecraftVersion::V_1_19_4
        ));
        assert!(sends_registry("mob_effect", JavaMinecraftVersion::V_1_19_3));
    }

    #[test]
    fn arguments_match_core_26_3_encoding() {
        let argument = |name, parser, suggestion| ProtoNode {
            children: Box::new([]),
            node_type: ProtoNodeType::Argument {
                name,
                is_executable: true,
                redirect_target: None,
                parser,
                override_suggestion_type: suggestion,
                restricted: false,
            },
        };
        let nodes = || {
            vec![
                ProtoNode {
                    children: (1..=7).map(VarInt).collect(),
                    node_type: ProtoNodeType::Root,
                },
                argument(
                    "word",
                    ArgumentType::String(StringProtoArgBehavior::SingleWord),
                    None,
                ),
                argument(
                    "greedy",
                    ArgumentType::String(StringProtoArgBehavior::GreedyPhrase),
                    Some(SuggestionProviders::AvailableSounds),
                ),
                argument(
                    "time",
                    ArgumentType::Time {
                        min: 1,
                        max: i32::MAX,
                    },
                    None,
                ),
                argument("holder", ArgumentType::ScoreHolder { flags: 1 }, None),
                argument(
                    "pos",
                    ArgumentType::Vec3 {
                        center_correct: true,
                    },
                    None,
                ),
                argument(
                    "count",
                    ArgumentType::Integer {
                        min: Some(1),
                        max: Some(64),
                    },
                    None,
                ),
                argument("target", ArgumentType::Entity { flags: 3 }, None),
            ]
            .into_boxed_slice()
        };
        let mut current = Vec::new();
        CCommands::new(nodes(), VarInt(0))
            .write_packet_data(&mut current, &pumpkin_data::packet::CURRENT_MC_VERSION)
            .unwrap();
        let version = JavaMinecraftVersion::V_26_3;
        let mut expected = Vec::new();
        CCommands::new(nodes(), VarInt(0))
            .write_packet_data(&mut expected, &version)
            .unwrap();
        assert_eq!(commands_from_current(&current, version), Some(expected));
    }
}
