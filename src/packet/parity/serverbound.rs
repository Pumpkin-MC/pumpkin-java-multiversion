//! Safety net for what older clients send, in every supported version.
//!
//! [`samples`] writes each packet in the client's layout, translates it and compares the result
//! with the packet core reads from that layout, so core decides what stands in for missing fields.
//! A sample marked `since` starts at the first version core writes correctly.
//! [`older_layouts`] has client bytes and results written out for layouts before that.
//! Every packet a version can send must be compared, except for [`UNCHECKED`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::ops::Range;

use pumpkin_data::{
    block_rotation::Rotation, item::Item, item_stack::ItemStack, packet::CURRENT_MC_VERSION,
};
use pumpkin_protocol::{
    ClientPacket, ConnectionState, ServerPacket, VarInt,
    codec::{item_stack_seralizer::OptionalItemStackHash, var_long::VarLong},
    java::server::play::*,
};
use pumpkin_util::{
    Difficulty, GameMode, identifier::Identifier, math::vector3::Vector3,
    version::JavaMinecraftVersion,
};

use super::{BLOCK, ENTITY, POSITION, UUID, VERSION, empty, nbt_bytes, show, stack, text};
use crate::{
    legacy::{
        KNOWN_VERSIONS,
        ids::{self, serverbound::play},
    },
    packet::translator::PacketTranslator,
};

/// Wrong translations, with the first and last version they affect. A fix has to remove its entry.
const KNOWN_DEVIATIONS: &[(&str, JavaMinecraftVersion, JavaMinecraftVersion)] = {
    use JavaMinecraftVersion as V;
    &[
        // The block position keeps its layout from before 1.14
        ("BLOCK_ENTITY_TAG_QUERY", V::V_1_13, V::V_1_13_2),
        ("SET_COMMAND_BLOCK", V::V_1_13, V::V_1_13_2),
        ("SET_STRUCTURE_BLOCK", V::V_1_13, V::V_1_13_2),
        // A list of seen messages, read as an offset
        ("CHAT_ACK", V::V_1_19_1, V::V_1_19_1),
        // No id, and fields core does not expect
        ("COMMAND_SUGGESTION", V::V_1_7_2, V::V_1_12_2),
        // A recipe name (before 1.13 the client's own id), read as a display id
        ("PLACE_RECIPE", V::V_1_12, V::V_1_21),
        ("RECIPE_BOOK_SEEN_RECIPE", V::V_1_16_2, V::V_1_21),
        // Effects are -1 instead of absent
        ("SET_BEACON", V::V_1_13, V::V_1_18_2),
        // The priorities are missing, before 1.16 also the target and joint
        ("SET_JIGSAW_BLOCK", V::V_1_14, V::V_1_20_2),
    ]
};

/// Packets no sample covers, with the first and last version, and why.
const UNCHECKED: &[(ids::PacketId, JavaMinecraftVersion, JavaMinecraftVersion)] = &[
    // The whole book as a stack; core reads no pages from it
    (
        play::EDIT_BOOK,
        JavaMinecraftVersion::V_1_13,
        JavaMinecraftVersion::V_1_17,
    ),
];

const SIGNATURE: [u8; 256] = [7; 256];

/// The id `version` sends the packet `current` as, under whatever name it had.
fn client_id(current: i32, version: JavaMinecraftVersion) -> Option<i32> {
    (0..256).find(|&id| {
        ids::serverbound_to_current(ConnectionState::Play, id, version) == Some(current)
    })
}

fn encode(packet: &impl ClientPacket, version: JavaMinecraftVersion) -> Vec<u8> {
    let mut out = Vec::new();
    packet.write_packet_data(&mut out, &version).unwrap();
    out
}

/// Collects what every sample turned into.
#[derive(Default)]
struct Report {
    /// Version and client id of every comparison.
    compared: BTreeSet<(JavaMinecraftVersion, i32)>,
    deviations: BTreeMap<(&'static str, JavaMinecraftVersion), String>,
}

impl Report {
    fn check<P>(
        &mut self,
        name: &'static str,
        id: ids::PacketId,
        since: JavaMinecraftVersion,
        packet: &P,
    ) where
        P: ClientPacket + ServerPacket<'static>,
    {
        let id = id.current();
        assert_eq!(P::to_id(CURRENT_MC_VERSION), id, "{name}: wrong struct");

        for &version in KNOWN_VERSIONS {
            if version < since || version == CURRENT_MC_VERSION {
                continue;
            }
            let Some(client_id) = client_id(id, version) else {
                continue;
            };
            let client: &'static [u8] = encode(packet, version).leak();
            let mut rest = client;
            let read = P::read(&mut rest, &version)
                .unwrap_or_else(|error| panic!("{name}: core can't read {version}: {error}"));
            assert!(rest.is_empty(), "{name}: core reads {version} partly");
            let expected = Some((id, encode(&read, CURRENT_MC_VERSION)));
            // Nothing is lost between the two newest versions
            if version == VERSION {
                assert_eq!(
                    expected,
                    Some((id, encode(packet, CURRENT_MC_VERSION))),
                    "{name}: core reads {version} wrong"
                );
            }

            self.compare(name, version, client_id, client, expected);
        }
    }

    /// `client` as each of `versions` sends it, and the payload it becomes; `None` drops it.
    fn check_older(
        &mut self,
        name: &'static str,
        id: ids::PacketId,
        versions: Range<JavaMinecraftVersion>,
        client: &[u8],
        expected: Option<Vec<u8>>,
    ) {
        let id = id.current();
        let expected = expected.map(|payload| (id, payload));
        for &version in KNOWN_VERSIONS {
            if versions.contains(&version) {
                let client_id = client_id(id, version)
                    .unwrap_or_else(|| panic!("{name}: {version} has no such packet"));
                self.compare(name, version, client_id, client, expected.clone());
            }
        }
    }

    fn compare(
        &mut self,
        name: &'static str,
        version: JavaMinecraftVersion,
        client_id: i32,
        client: &[u8],
        expected: Option<(i32, Vec<u8>)>,
    ) {
        self.compared.insert((version, client_id));
        // Core reads a missing rotation as zero
        let actual =
            PacketTranslator::translate_incoming_packet(client_id, client, version, || (0.0, 0.0));
        if actual != expected {
            let report = self.deviations.entry((name, version)).or_default();
            let _ = writeln!(report, "  expected {}", show(expected.as_ref()));
            let _ = writeln!(report, "  actual   {}", show(actual.as_ref()));
        }
    }
}

macro_rules! samples {
    ($report:ident: $($name:ident $(since $since:ident)? => $packet:expr;)*) => {
        $($report.check(
            stringify!($name),
            play::$name,
            samples!(@since $($since)?),
            &$packet,
        );)*
    };
    (@since) => { JavaMinecraftVersion::V_1_7_2 };
    (@since $since:ident) => { JavaMinecraftVersion::$since };
}

/// Stone, without components.
fn hash() -> OptionalItemStackHash {
    OptionalItemStackHash::read(&mut [1, 1, 5, 0, 0].as_slice()).unwrap()
}

fn click() -> SClickSlot {
    SClickSlot {
        sync_id: VarInt(3),
        revision: VarInt(300),
        slot: 36,
        button: 1,
        mode: SlotActionType::Swap,
        length_of_array: VarInt(2),
        array_of_changed_slots: vec![(36, hash()), (5, OptionalItemStackHash(None))],
        carried_item: hash(),
    }
}

fn player_action(status: Status) -> SPlayerAction {
    SPlayerAction {
        status: VarInt(status as i32),
        position: BLOCK,
        face: 1,
        sequence: VarInt(300),
    }
}

fn player_command(action: Action) -> SPlayerCommand {
    SPlayerCommand {
        entity_id: ENTITY,
        action,
        jump_boost: VarInt(90),
    }
}

fn sign(is_front_text: bool) -> SUpdateSign<'static> {
    SUpdateSign {
        location: BLOCK,
        is_front_text,
        line_1: "one",
        line_2: "two",
        line_3: "",
        line_4: "four",
    }
}

#[expect(clippy::too_many_lines)]
fn samples(report: &mut Report) {
    let nbt: &'static [u8] = Box::leak(nbt_bytes());
    samples! {report:
        ACCEPT_TELEPORTATION => SConfirmTeleport {
            teleport_id: VarInt(300), position: POSITION, yaw: 90.0, pitch: -10.0,
        };
        ATTACK => SAttack { entity_id: ENTITY };
        BLOCK_ENTITY_TAG_QUERY => SBlockEntityTagQuery {
            transaction_id: VarInt(3), location: BLOCK,
        };
        BUNDLE_ITEM_SELECTED => SBundleItemSelected {
            slot_id: VarInt(3), selected_item_index: VarInt(-1),
        };
        CHANGE_DIFFICULTY => SChangeDifficulty::new(Difficulty::Hard);
        CHANGE_GAME_MODE => SChangeGameMode { game_mode: GameMode::Spectator };
        CHAT since V_1_19_3 => SChatMessage {
            message: "hello",
            timestamp: 1000,
            salt: -5,
            signature: Some(&SIGNATURE),
            message_count: VarInt(3),
            acknowledged: &[1, 2, 3],
            checksum: 9,
        };
        CHAT_ACK since V_1_19_3 => SChatAck { offset: VarInt(300) };
        CHAT_COMMAND => SChatCommand { command: "say hello" };
        CHAT_COMMAND_SIGNED => SChatCommandSigned {
            command: "say hello",
            timestamp: 1000,
            salt: -5,
            argument_signatures: vec![ArgumentSignature { name: "message", signature: &SIGNATURE }],
            message_count: VarInt(3),
            acknowledged: &[1, 2, 3],
            checksum: 9,
        };
        CHAT_SESSION_UPDATE => SPlayerSession {
            session_id: UUID,
            expires_at: 1000,
            public_key: Box::new([1, 2, 3]),
            key_signature: Box::new([4, 5]),
        };
        CHUNK_BATCH_RECEIVED => SChunkBatch { chunks_per_tick: 12.5 };
        CLIENT_COMMAND => SClientCommand::new(VarInt(SClientCommand::REQUEST_STATS));
        CLIENT_INFORMATION since V_1_8 => SClientInformationPlay {
            locale: "de_de",
            view_distance: 12,
            chat_mode: VarInt(1),
            chat_colors: true,
            skin_parts: 0x7f,
            main_hand: VarInt(0),
            text_filtering: true,
            server_listing: false,
        };
        CLIENT_TICK_END => SClientTickEnd;
        COMMAND_SUGGESTION since V_1_13 => SCommandSuggestion { id: VarInt(300), command: "/give" };
        CONFIGURATION_ACKNOWLEDGED => SConfigurationAcknowledged;
        CONTAINER_BUTTON_CLICK => SContainerButtonClick {
            window_id: VarInt(3), button_id: VarInt(2),
        };
        CONTAINER_CLICK since V_1_21_5 => click();
        CONTAINER_CLOSE => SCloseContainer { window_id: VarInt(3) };
        CONTAINER_SLOT_STATE_CHANGED => SContainerSlotStateChanged {
            slot_id: VarInt(4), container_id: VarInt(3), new_state: true,
        };
        COOKIE_RESPONSE => SCookieResponse { key: "minecraft:cookie", payload: Some(&[1, 2, 3]) };
        CUSTOM_CLICK_ACTION => SCustomClickAction { action_id: "minecraft:a", payload: None };
        CUSTOM_CLICK_ACTION => SCustomClickAction {
            action_id: "minecraft:a", payload: Some(nbt),
        };
        CUSTOM_PAYLOAD => SCustomPayload { channel: "minecraft:brand", data: b"\x07vanilla" };
        DEBUG_SUBSCRIPTION_REQUEST => SDebugSubscriptionRequest { sample_type: VarInt(0) };
        EDIT_BOOK since V_1_17_1 => SEditBook {
            slot: VarInt(3), pages: vec!["one", "two"], title: Some("Title"),
        };
        ENTITY_TAG_QUERY => SEntityTagQuery { transaction_id: VarInt(3), entity_id: ENTITY };
        INTERACT => SInteract {
            entity_id: ENTITY,
            r#type: VarInt(ActionType::InteractAt as i32),
            target_position: Some(Vector3::new(0.5, 1.0, -0.25)),
            hand: Some(VarInt(1)),
            sneaking: true,
        };
        JIGSAW_GENERATE => SJigsawGenerate {
            pos: BLOCK, levels: VarInt(7), keep_jigsaws: true,
        };
        KEEP_ALIVE => SKeepAlive { keep_alive_id: 1234 };
        LOCK_DIFFICULTY => SLockDifficulty { locked: true };
        MOVE_PLAYER_POS => SPlayerPosition { position: POSITION, collision: 1 };
        MOVE_PLAYER_POS_ROT => SPlayerPositionRotation {
            position: POSITION, yaw: 90.0, pitch: -10.0, collision: 1,
        };
        MOVE_PLAYER_ROT => SPlayerRotation {
            yaw: 90.0, pitch: -10.0, ground: true, horizontal_collision: false,
        };
        MOVE_PLAYER_STATUS_ONLY => SSetPlayerGround {
            on_ground: true, horizontal_collision: false,
        };
        MOVE_VEHICLE => SMoveVehicle {
            x: 12.5, y: 64.0, z: -7.25, yaw: 90.0, pitch: -10.0, on_ground: true,
        };
        PADDLE_BOAT => SPaddleBoat { left_paddle: true, right_paddle: false };
        PICK_ITEM_FROM_BLOCK => SPickItemFromBlock { pos: BLOCK, include_data: true };
        PICK_ITEM_FROM_ENTITY => SPickItemFromEntity { id: ENTITY, include_data: true };
        PING_REQUEST => SPlayPingRequest { payload: 1234 };
        PLACE_RECIPE since V_1_21_2 => SPlaceRecipe {
            container_id: 3, recipe_display_id: VarInt(300), use_max_items: true,
        };
        PLAYER_ABILITIES => SPlayerAbilities::new(2, None, None);
        PLAYER_ACTION since V_1_8 => player_action(Status::StartedDigging);
        PLAYER_ACTION since V_1_8 => player_action(Status::CancelledDigging);
        PLAYER_ACTION since V_1_8 => player_action(Status::FinishedDigging);
        PLAYER_ACTION since V_1_8 => player_action(Status::DropItemStack);
        PLAYER_ACTION since V_1_8 => player_action(Status::DropItem);
        PLAYER_ACTION since V_1_8 => player_action(Status::ReleaseItemInUse);
        PLAYER_ACTION since V_1_8 => player_action(Status::SwapItem);
        PLAYER_ACTION since V_1_8 => player_action(Status::SpearJab);
        PLAYER_ACTION since V_26_3 => player_action(Status::ChangeDestroyDirection);
        PLAYER_COMMAND => player_command(Action::LeaveBed);
        PLAYER_COMMAND => player_command(Action::StartSprinting);
        PLAYER_COMMAND => player_command(Action::StopSprinting);
        PLAYER_COMMAND => player_command(Action::StartHorseJump);
        PLAYER_COMMAND => player_command(Action::StopHorseJump);
        PLAYER_COMMAND => player_command(Action::OpenVehicleInventory);
        PLAYER_COMMAND => player_command(Action::StartFlyingElytra);
        PLAYER_INPUT since V_1_21_2 => SPlayerInput {
            input: SPlayerInput::FORWARD | SPlayerInput::RIGHT | SPlayerInput::JUMP
                | SPlayerInput::SNEAK,
        };
        PLAYER_LOADED => SPlayerLoaded;
        PONG => SPlayPong { id: 1234 };
        PUNCH => SSwingArm { hand: VarInt(0) };
        RECIPE_BOOK_CHANGE_SETTINGS => SRecipeBookChangeSettings {
            book_type: VarInt(2), is_open: true, is_filtering: false,
        };
        RECIPE_BOOK_SEEN_RECIPE since V_1_21_2 => SRecipeBookSeenRecipe { recipe_display_id: VarInt(300) };
        RENAME_ITEM => SRenameItem { item_name: "Sword" };
        RESOURCE_PACK since V_1_20_3 => SPlayResourcePack { uuid: UUID, result: VarInt(3) };
        SEEN_ADVANCEMENTS => SSeenAdvancement::OpenTab(Identifier::vanilla_static("story/root"));
        SEEN_ADVANCEMENTS => SSeenAdvancement::CloseTab;
        SELECT_TRADE => SSelectTrade { selected_slot: VarInt(3) };
        SET_BEACON since V_1_19 => SSetBeacon {
            primary_effect: Some(VarInt(1)), secondary_effect: None,
        };
        SET_CARRIED_ITEM => SSetHeldItem { slot: 4 };
        SET_COMMAND_BLOCK => SSetCommandBlock {
            pos: BLOCK, command: "say hello", mode: VarInt(1), flags: 5,
        };
        SET_COMMAND_MINECART => SSetCommandMinecart {
            entity_id: ENTITY, command: "say hello", track_output: true,
        };
        SET_CREATIVE_MODE_SLOT since V_1_20_5 => SSetCreativeSlot::new(36, stack());
        SET_CREATIVE_MODE_SLOT since V_1_20_5 => SSetCreativeSlot::new(36, empty());
        SET_GAME_RULE => SSetGameRule {
            entries: vec![GameRuleEntry { game_rule_key: "minecraft:pvp", value: "false" }],
        };
        SET_JIGSAW_BLOCK => SSetJigsawBlock {
            pos: BLOCK,
            name: "minecraft:a",
            target: "minecraft:b",
            pool: "minecraft:c",
            final_state: "minecraft:air",
            joint: "rollable",
            selection_priority: VarInt(1),
            placement_priority: VarInt(2),
        };
        SET_STRUCTURE_BLOCK => SSetStructureBlock {
            location: BLOCK,
            action: VarInt(SSetStructureBlock::ACTION_SAVE_AREA),
            mode: VarInt(SSetStructureBlock::MODE_LOAD),
            name: "minecraft:house",
            offset_x: -1,
            offset_y: 2,
            offset_z: 3,
            size_x: 4,
            size_y: 5,
            size_z: 6,
            mirror: VarInt(1),
            rotation: VarInt(2),
            metadata: "data",
            integrity: 0.5,
            seed: VarLong(1234),
            flags: 5,
        };
        SET_TEST_BLOCK => SSetTestBlock {
            position: BLOCK, mode: TestBlockMode::Fail, message: "hello",
        };
        SIGN_UPDATE since V_1_8 => sign(true);
        SIGN_UPDATE since V_1_8 => sign(false);
        SPECTATOR_ACTION => SSpectateEntity { target: VarInt(8) };
        TELEPORT_TO_ENTITY => STeleportToEntity { target: UUID };
        TEST_INSTANCE_BLOCK_ACTION => STestInstanceBlockAction {
            pos: BLOCK,
            action: TestInstanceBlockAction::Set,
            data: TestInstanceBlockData {
                test: Some("minecraft:always_pass"),
                size: VarIntVector3 { x: VarInt(1), y: VarInt(2), z: VarInt(3) },
                rotation: Rotation::Rotate180,
                ignore_entities: true,
                status: TestInstanceBlockStatus::Running,
                error_message: Some(text("failed")),
            },
        };
        USE_ITEM => SUseItem { hand: VarInt(1), sequence: VarInt(300), yaw: 90.0, pitch: -10.0 };
        USE_ITEM_ON => SUseItemOn {
            hand: VarInt(1),
            position: BLOCK,
            face: VarInt(3),
            cursor_pos: Vector3::new(0.5, 0.25, 1.0),
            inside_block: true,
            is_against_world_border: true,
            sequence: VarInt(300),
        };
    }
}

/// Layouts core reads but does not write.
fn older_layouts(report: &mut Report) {
    use JavaMinecraftVersion as V;

    let command = encode(
        &SCommandSuggestion {
            id: VarInt(0),
            command: "/give",
        },
        CURRENT_MC_VERSION,
    );
    for (versions, client) in [
        (V::V_1_7_2..V::V_1_8, &b"\x05/give"[..]),
        // No block position
        (V::V_1_8..V::V_1_9, b"\x05/give\0"),
        // Not from a command block, no block position
        (V::V_1_9..V::V_1_13, b"\x05/give\0\0"),
    ] {
        report.check_older(
            "COMMAND_SUGGESTION",
            play::COMMAND_SUGGESTION,
            versions,
            client,
            Some(command.clone()),
        );
    }

    // Signatures from before 1.19.3 mean nothing to core, so only the message is kept
    let chat = encode(
        &SChatMessage {
            message: "hello",
            timestamp: 0,
            salt: 0,
            signature: None,
            message_count: VarInt(0),
            acknowledged: &[0; 3],
            checksum: 0,
        },
        CURRENT_MC_VERSION,
    );
    // Timestamp, salt, signature, not previewed
    let signed = [b"\x05hello".as_slice(), &[1; 16], &[2, 7, 7, 0]].concat();
    for (versions, client) in [
        (V::V_1_7_2..V::V_1_19, b"\x05hello".to_vec()),
        (V::V_1_19..V::V_1_19_1, signed.clone()),
        // No seen messages, no last received one
        (V::V_1_19_1..V::V_1_19_3, [&signed[..], &[0, 0]].concat()),
    ] {
        report.check_older("CHAT", play::CHAT, versions, &client, Some(chat.clone()));
    }
    // No seen messages, no last received one
    report.check_older(
        "CHAT_ACK",
        play::CHAT_ACK,
        V::V_1_19_1..V::V_1_19_3,
        &[0, 0],
        None,
    );
    // The difficulty sits before the cape flag
    report.check_older(
        "CLIENT_INFORMATION",
        play::CLIENT_INFORMATION,
        V::V_1_7_2..V::V_1_8,
        b"\x05de_de\x0c\x01\x01\x02\x01",
        Some(encode(
            &SClientInformationPlay {
                locale: "de_de",
                view_distance: 12,
                chat_mode: VarInt(1),
                chat_colors: true,
                skin_parts: 1,
                main_hand: VarInt(1),
                text_filtering: false,
                server_listing: true,
            },
            CURRENT_MC_VERSION,
        )),
    );
    report.check_older(
        "PLAYER_ACTION",
        play::PLAYER_ACTION,
        V::V_1_7_2..V::V_1_8,
        &[1, 0, 0, 0, 1, 64, 0xff, 0xff, 0xff, 0xfe, 1],
        Some(encode(
            &SPlayerAction {
                sequence: VarInt(0),
                ..player_action(Status::CancelledDigging)
            },
            CURRENT_MC_VERSION,
        )),
    );
    // Sideways 0.98 (left), forward -0.98 (back), then jump and sneak
    let floats = [0x3f, 0x7a, 0xe1, 0x48, 0xbf, 0x7a, 0xe1, 0x48];
    for (versions, flags) in [
        (V::V_1_7_2..V::V_1_8, &[1, 1][..]),
        (V::V_1_8..V::V_1_21_2, &[3]),
    ] {
        report.check_older(
            "PLAYER_INPUT",
            play::PLAYER_INPUT,
            versions,
            &[&floats, flags].concat(),
            Some(encode(
                &SPlayerInput {
                    input: SPlayerInput::BACKWARD
                        | SPlayerInput::LEFT
                        | SPlayerInput::JUMP
                        | SPlayerInput::SNEAK,
                },
                CURRENT_MC_VERSION,
            )),
        );
    }
    report.check_older(
        "SIGN_UPDATE",
        play::SIGN_UPDATE,
        V::V_1_7_2..V::V_1_8,
        b"\0\0\0\x01\0\x40\xff\xff\xff\xfe\x03one\x03two\0\x04four",
        Some(encode(&sign(true), CURRENT_MC_VERSION)),
    );

    // Recipes have no names for core, so there is nothing to place or mark
    for (versions, client) in [
        // Action number, no items to return or place
        (V::V_1_12..V::V_1_12_1, &[3, 0, 5, 0, 0, 0, 0][..]),
        (V::V_1_12_1..V::V_1_13, &[3, 9, 1]),
        (V::V_1_13..V::V_1_21_2, b"\x03\x0fminecraft:stick\x01"),
    ] {
        report.check_older("PLACE_RECIPE", play::PLACE_RECIPE, versions, client, None);
    }
    report.check_older(
        "RECIPE_BOOK_SEEN_RECIPE",
        play::RECIPE_BOOK_SEEN_RECIPE,
        V::V_1_16_2..V::V_1_21_2,
        b"\x0fminecraft:stick",
        None,
    );

    let resource_pack = encode(
        &SPlayResourcePack {
            uuid: uuid::Uuid::nil(),
            result: VarInt(3),
        },
        CURRENT_MC_VERSION,
    );
    for (versions, client) in [
        (V::V_1_8..V::V_1_10, &b"\x04hash\x03"[..]),
        (V::V_1_10..V::V_1_20_3, b"\x03"),
    ] {
        report.check_older(
            "RESOURCE_PACK",
            play::RESOURCE_PACK,
            versions,
            client,
            Some(resource_pack.clone()),
        );
    }

    report.check_older(
        "SET_BEACON",
        play::SET_BEACON,
        V::V_1_13..V::V_1_19,
        &[1, 0xff, 0xff, 0xff, 0xff, 0x0f],
        Some(encode(
            &SSetBeacon {
                primary_effect: Some(VarInt(1)),
                secondary_effect: None,
            },
            CURRENT_MC_VERSION,
        )),
    );
}

/// Five stone in the stack layouts before 1.21.5, without NBT or components.
const STONE_1_7: &[u8] = &[0, 1, 5, 0, 0, 0xff, 0xff];
const STONE_1_8: &[u8] = &[0, 1, 5, 0, 0, 0];
const STONE_1_13: &[u8] = &[0, 1, 5, 0];
const STONE_1_13_2: &[u8] = &[1, 1, 5, 0];
const STONE_1_20_5: &[u8] = &[5, 1, 0, 0];

/// Inventory packets with stacks from before 1.21.5.
fn older_stacks(report: &mut Report) {
    use JavaMinecraftVersion as V;

    let creative = encode(&SSetCreativeSlot::new(36, stack()), CURRENT_MC_VERSION);
    for (versions, stone) in [
        (V::V_1_7_2..V::V_1_8, STONE_1_7),
        (V::V_1_8..V::V_1_13, STONE_1_8),
        (V::V_1_13..V::V_1_13_2, STONE_1_13),
        (V::V_1_13_2..V::V_1_20_5, STONE_1_13_2),
    ] {
        report.check_older(
            "SET_CREATIVE_MODE_SLOT",
            play::SET_CREATIVE_MODE_SLOT,
            versions,
            &[&[0, 36], stone].concat(),
            Some(creative.clone()),
        );
    }

    // Damage picks the variant
    report.check_older(
        "SET_CREATIVE_MODE_SLOT",
        play::SET_CREATIVE_MODE_SLOT,
        V::V_1_8..V::V_1_13,
        &[0, 36, 0, 1, 5, 0, 1, 0],
        Some(encode(
            &SSetCreativeSlot::new(36, ItemStack::new(5, &Item::GRANITE).into()),
            CURRENT_MC_VERSION,
        )),
    );

    // An unknown state id makes core resend the container, so the clicked item is not needed
    let unsynced = encode(
        &SClickSlot {
            revision: VarInt(-1),
            length_of_array: VarInt(0),
            array_of_changed_slots: Vec::new(),
            carried_item: OptionalItemStackHash(None),
            ..click()
        },
        CURRENT_MC_VERSION,
    );
    for (versions, stone) in [
        (V::V_1_7_2..V::V_1_8, STONE_1_7),
        (V::V_1_8..V::V_1_13, STONE_1_8),
        (V::V_1_13..V::V_1_13_2, STONE_1_13),
        (V::V_1_13_2..V::V_1_17, STONE_1_13_2),
    ] {
        // Container, slot, button, action number, mode
        let client = [&[3, 0, 36, 1, 0, 9, 2], stone].concat();
        report.check_older(
            "CONTAINER_CLICK",
            play::CONTAINER_CLICK,
            versions,
            &client,
            Some(unsynced.clone()),
        );
    }
    for (versions, state_id, revision, stone) in [
        (V::V_1_17..V::V_1_17_1, &[][..], -1, STONE_1_13_2),
        (V::V_1_17_1..V::V_1_20_5, &[0xac, 2], 300, STONE_1_13_2),
        (V::V_1_20_5..V::V_1_21_5, &[0xac, 2], 300, STONE_1_20_5),
    ] {
        // Slot, button, mode, then stone in slot 36, nothing in slot 5 and stone carried
        let client = [
            &[3],
            state_id,
            &[0, 36, 1, 2, 2, 0, 36],
            stone,
            &[0, 5, 0],
            stone,
        ]
        .concat();
        let expected = SClickSlot {
            revision: VarInt(revision),
            ..click()
        };
        report.check_older(
            "CONTAINER_CLICK",
            play::CONTAINER_CLICK,
            versions,
            &client,
            Some(encode(&expected, CURRENT_MC_VERSION)),
        );
    }
}

fn run() -> Report {
    let mut report = Report::default();
    samples(&mut report);
    older_layouts(&mut report);
    older_stacks(&mut report);
    report
}

#[test]
fn every_play_packet_reaches_core() {
    let deviations = run().deviations;
    let known = |name: &str, version: JavaMinecraftVersion| {
        KNOWN_DEVIATIONS
            .iter()
            .any(|&(known, first, last)| known == name && (first..=last).contains(&version))
    };
    let mut message = String::new();
    for ((name, version), deviation) in &deviations {
        if !known(name, *version) {
            let _ = writeln!(message, "{name} from {version}\n{deviation}");
        }
    }
    assert!(message.is_empty(), "not what core reads:\n{message}");

    let mut fixed = Vec::new();
    for &(name, first, last) in KNOWN_DEVIATIONS {
        for &version in KNOWN_VERSIONS {
            if (first..=last).contains(&version) && !deviations.contains_key(&(name, version)) {
                fixed.push(format!("{name} from {version}"));
            }
        }
    }
    assert!(fixed.is_empty(), "remove from KNOWN_DEVIATIONS: {fixed:?}");
}

#[test]
fn every_play_packet_is_compared_in_every_version() {
    let compared = run().compared;
    let mut missing = Vec::new();
    let mut stale = Vec::new();
    for &version in KNOWN_VERSIONS {
        if version == CURRENT_MC_VERSION {
            continue;
        }
        for client_id in 0..256 {
            let Some(id) = ids::serverbound_to_current(ConnectionState::Play, client_id, version)
            else {
                continue;
            };
            let unchecked = UNCHECKED.iter().any(|(packet, first, last)| {
                packet.current() == id && (*first..=*last).contains(&version)
            });
            match (compared.contains(&(version, client_id)), unchecked) {
                (false, false) => missing.push(format!("{version}: {client_id} ({id})")),
                (true, true) => stale.push(format!("{version}: {client_id} ({id})")),
                _ => {}
            }
        }
    }
    assert!(
        missing.is_empty(),
        "client (current) ids without a sample: {missing:#?}"
    );
    assert!(stale.is_empty(), "remove from UNCHECKED: {stale:#?}");
}
