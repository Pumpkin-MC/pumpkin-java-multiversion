//! Safety net for the newest translated versions: every clientbound play packet, encoded for the
//! current version and translated back, must equal the older layout `pumpkin-protocol` writes.
//!
//! The samples are the same for both encodings, so they only use ids that did not move and values
//! both versions can express. [`KNOWN_DEVIATIONS`] lists what is still wrong; a fix has to remove
//! its entry. When core moves to a new version, the version it left joins [`VERSIONS`].
//! [`serverbound`] does the same for what clients send.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use pumpkin_data::{
    Advancement, Block,
    advancement_data::{
        AdvancementDisplay, AdvancementProgressData, AdvancementReward, Criteria, FrameType,
    },
    dimension::Dimension,
    item::Item,
    item_stack::ItemStack,
    packet::CURRENT_MC_VERSION,
    particle::Particle,
    scoreboard::ScoreboardDisplaySlot,
    sound::SoundCategory,
    tag::RegistryKey,
};
use pumpkin_nbt::{Nbt, compound::NbtCompound};
use pumpkin_protocol::{
    ClientPacket, ConnectionState, IdOr, Label, Link, LinkType, NumberFormat, PositionFlag,
    Property as ProfileProperty, SoundEvent, VarInt,
    codec::{bit_set::BitSet, item_stack_seralizer::ItemStackSerializer, var_long::VarLong},
    java::client::{dialog::DialogNBT, play::*},
};
use pumpkin_util::{
    identifier::Identifier,
    math::{position::BlockPos, vector2::Vector2, vector3::Vector3},
    text::TextComponent,
    version::JavaMinecraftVersion,
};

use super::{shares_current_layouts, translator::PacketTranslator};
use crate::{
    legacy::ids::{self, clientbound::play},
    translate::entity_data,
};

mod serverbound;

/// The versions core spoke before the current one, newest first. Core still writes their layouts.
const VERSIONS: &[JavaMinecraftVersion] =
    &[JavaMinecraftVersion::V_26_4, JavaMinecraftVersion::V_26_3];

/// Packets whose translation is known to be wrong.
const KNOWN_DEVIATIONS: &[&str] = &[];

/// Packets without a sample, and why.
const UNSAMPLED: &[(ids::PacketId, &str)] = &[
    (play::ADD_TRANSIENT_BLOCK, "core has no such packet"),
    (
        play::PLACE_GHOST_RECIPE,
        "core writes a recipe id where vanilla has a recipe display",
    ),
    (
        play::RECIPE_BOOK_ADD,
        "core always writes every recipe, with item ids that moved",
    ),
];

const POSITION: Vector3<f64> = Vector3::new(12.5, 64.0, -7.25);
const DELTA: Vector3<f64> = Vector3::new(0.25, -0.5, 1.0);
const BLOCK: BlockPos = BlockPos::new(1, 64, -2);
const UUID: uuid::Uuid = uuid::Uuid::from_u128(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
const ENTITY: VarInt = VarInt(7);
/// The client the packets are for, not shared with other tests.
const VIEWER: u128 = 0x7061_7269_7479;

fn text(content: &'static str) -> TextComponent {
    TextComponent::text(content)
}

fn stack() -> ItemStackSerializer<'static> {
    ItemStack::new(5, &Item::STONE).into()
}

fn empty() -> ItemStackSerializer<'static> {
    ItemStack::EMPTY.clone().into()
}

/// A particle without options, which core does not write.
fn explosion_particle() -> VarInt {
    VarInt(i32::from(Particle::Explosion.to_id()))
}

/// Core's own advancements all have icons whose item id moved.
const ADVANCEMENT: &Advancement = &Advancement {
    id: Identifier::vanilla_static("story/test"),
    parent: Some(Identifier::vanilla_static("story/root")),
    send_telemetry: true,
    display: Some(&AdvancementDisplay::new(
        "advancements.story.root.title",
        "advancements.story.root.description",
        ItemStack::static_new_java(1, &Item::STONE),
        FrameType::Goal,
        Some("minecraft:gui/advancements/backgrounds/stone"),
        true,
        false,
        true,
        1.5,
        2.5,
    )),
    reward: &AdvancementReward {
        experience: 0,
        recipes: &[],
    },
    requirements: &[&["one", "two"], &["three"]],
    criteria: &["one", "two", "three"],
    criteria_definitions: &[],
};

fn nbt() -> NbtCompound {
    let mut nbt = NbtCompound::new();
    nbt.put_int("answer", 42);
    nbt
}

fn nbt_bytes() -> Box<[u8]> {
    Nbt::from(nbt()).write_unnamed().to_vec().into_boxed_slice()
}

fn light() -> LightData {
    LightData {
        trust_edges: true,
        sky_light_mask: BitSet::from_u64(0b10),
        block_light_mask: BitSet::from_u64(0b100),
        empty_sky_light_mask: BitSet::from_u64(0b1000),
        empty_block_light_mask: BitSet::from_u64(0b1_0000),
        sky_light_arrays: vec![vec![0x12; 2048]],
        block_light_arrays: vec![vec![0x34; 2048]],
    }
}

/// One section of a single block state and biome, which is the same in every version. Core
/// writes section data as given, so `translate::chunk` tests everything else.
fn chunk_section() -> Vec<u8> {
    let mut data = Vec::new();
    data.extend_from_slice(&4096i16.to_be_bytes());
    data.extend_from_slice(&0i16.to_be_bytes());
    data.extend_from_slice(&[0, 1, 0, 0]);
    data
}

fn spawn_data() -> PlayerSpawnData {
    // The hashed seed and the debug flag are gone in 26.4
    PlayerSpawnData::new(
        Dimension::THE_NETHER,
        0,
        1,
        -1,
        false,
        true,
        Some(("minecraft:overworld".into(), BLOCK)),
        VarInt(3),
        VarInt(63),
    )
}

/// `resource` is missing: 26.4 merged it with `resource_key`, which is what older clients get.
fn command_nodes() -> Box<[ProtoNode<'static>]> {
    let argument = |name, parser| ProtoNode {
        children: Box::new([]),
        node_type: ProtoNodeType::Argument {
            name,
            is_executable: true,
            redirect_target: None,
            parser,
            override_suggestion_type: None,
            restricted: false,
        },
    };
    Box::new([
        ProtoNode {
            children: Box::new([VarInt(1)]),
            node_type: ProtoNodeType::Root,
        },
        ProtoNode {
            children: (2..12).map(VarInt).collect(),
            node_type: ProtoNodeType::Literal {
                name: "give",
                is_executable: false,
                redirect_target: None,
                restricted: true,
            },
        },
        argument(
            "count",
            ArgumentType::Integer {
                min: Some(1),
                max: None,
            },
        ),
        argument("item", ArgumentType::ItemStack),
        argument(
            "mob",
            ArgumentType::ResourceKey {
                identifier: Identifier::vanilla_static("entity_type"),
            },
        ),
        argument("id", ArgumentType::Uuid),
        argument(
            "time",
            ArgumentType::Time {
                min: 5,
                max: i32::MAX,
            },
        ),
        argument("holder", ArgumentType::ScoreHolder { flags: 1 }),
        argument(
            "pos",
            ArgumentType::Vec3 {
                center_correct: true,
            },
        ),
        argument("target", ArgumentType::Entity { flags: 3 }),
        argument(
            "message",
            ArgumentType::String(StringProtoArgBehavior::GreedyPhrase),
        ),
        ProtoNode {
            children: Box::new([]),
            node_type: ProtoNodeType::Argument {
                name: "summon",
                is_executable: true,
                redirect_target: Some(1),
                parser: ArgumentType::ResourceLocation,
                override_suggestion_type: Some(SuggestionProviders::SummonableEntities),
                restricted: false,
            },
        },
    ])
}

/// Collects what every sample turned into.
#[derive(Default)]
struct Report {
    sampled: BTreeSet<i32>,
    deviations: BTreeMap<&'static str, String>,
}

impl Report {
    fn check<P: ClientPacket>(&mut self, name: &'static str, id: ids::PacketId, packet: &P) {
        assert_eq!(
            P::to_id(CURRENT_MC_VERSION),
            id.current(),
            "{name}: wrong struct"
        );
        self.sampled.insert(id.current());

        let mut current = Vec::new();
        packet
            .write_packet_data(&mut current, &CURRENT_MC_VERSION)
            .unwrap();
        for &version in VERSIONS {
            let mut expected = Vec::new();
            packet.write_packet_data(&mut expected, &version).unwrap();

            let actual = if shares_current_layouts(version) {
                Some((id.current(), current.clone()))
            } else {
                entity_data::for_viewer(VIEWER, || {
                    PacketTranslator::translate_outgoing_packet(id.current(), &current, version)
                })
            };
            let expected = (id.to_id(version) != -1).then_some((id.to_id(version), expected));
            if actual != expected {
                let report = self.deviations.entry(name).or_default();
                let _ = writeln!(report, "  {version} expected {}", show(expected.as_ref()));
                let _ = writeln!(report, "  {version} actual   {}", show(actual.as_ref()));
            }
        }
    }
}

fn show(packet: Option<&(i32, Vec<u8>)>) -> String {
    let Some((id, payload)) = packet else {
        return "dropped".to_string();
    };
    let mut out = format!("{id:#04x} [{} bytes] ", payload.len());
    for byte in payload.iter().take(160) {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

macro_rules! samples {
    ($report:ident: $($name:ident => $packet:expr;)*) => {
        $($report.check(stringify!($name), play::$name, &$packet);)*
    };
}

#[expect(clippy::too_many_lines)]
fn run_samples() -> Report {
    let mut report = Report::default();
    // Entity data needs the type from the ADD_ENTITY sample
    entity_data::join_viewer(VIEWER);
    let hello = text("hello");
    let world = text("world");
    let url = "https://example.com".to_string();
    let profile = [ProfileProperty {
        name: "textures".into(),
        value: "abc".into(),
        signature: None,
    }];
    let player_actions = [
        PlayerAction::AddPlayer {
            name: "Steve",
            properties: &profile,
        },
        PlayerAction::UpdateGameMode(1.into()),
        PlayerAction::UpdateListed(true),
        PlayerAction::UpdateLatency(20.into()),
        PlayerAction::UpdateDisplayName(Some(&hello)),
        PlayerAction::UpdateListOrder(3.into()),
        PlayerAction::UpdateHat(true),
    ];
    let players = [Player {
        uuid: UUID,
        actions: &player_actions,
    }];
    let player_flags = (PlayerInfoFlags::all() - PlayerInfoFlags::INITIALIZE_CHAT).bits();
    let section = chunk_section();
    let dialog = nbt();

    samples! { report:
        BUNDLE_DELIMITER => CBundleDelimiter;
        ADD_ENTITY => CSpawnEntity::new(
            ENTITY, UUID, VarInt(10), POSITION, -10.0, 90.0, 45.0, VarInt(0), DELTA,
        );
        ADD_ENTITY_MOTION => CAddEntityMotion::new(ENTITY, DELTA);
        ANIMATE => CEntityAnimation::new(ENTITY, Animation::LeaveBed);
        ANIMATE => CEntityAnimation::new(ENTITY, Animation::CriticalEffect);
        ANIMATE => CEntityAnimation::new(ENTITY, Animation::MagicCriticaleffect);
        SWING_ANIMATION => CSwingArm::new(ENTITY, true);
        AWARD_STATS => CAwardStats {
            stats: &[Statistic {
                category_id: VarInt(8),
                statistic_id: VarInt(2),
                value: VarInt(300),
            }],
        };
        BLOCK_CHANGED_ACK => CAcknowledgeBlockChange::new(VarInt(300));
        BLOCK_DESTRUCTION => CSetBlockDestroyStage::new(ENTITY, BLOCK, 5);
        BLOCK_ENTITY_DATA => CBlockEntityData::new(BLOCK, VarInt(1), nbt_bytes());
        BLOCK_EVENT => CBlockEvent::new(BLOCK, 1, 2, VarInt(1));
        BLOCK_UPDATE => CBlockUpdate::new(BLOCK, VarInt(1));
        BOSS_EVENT => CBossEvent::new(&UUID, BosseventAction::Add {
            title: text("boss"),
            health: 0.5,
            color: VarInt(2),
            division: VarInt(1),
            flags: 3,
        });
        BOSS_EVENT => CBossEvent::new(&UUID, BosseventAction::UpdateHealth(0.25));
        CHANGE_DIFFICULTY => CChangeDifficulty::new(2, true);
        CHUNK_BATCH_FINISHED => CChunkBatchEnd::new(9);
        CHUNK_BATCH_START => CChunkBatchStart;
        CHUNKS_BIOMES => CChunksBiomes::new(&[ChunkBiomeEntry {
            chunk_x: 3,
            chunk_z: -4,
            data: &[0, 0],
        }]);
        CLEAR_DIALOG => CPlayClearDialog::new();
        CLEAR_TITLES => CClearTitle::new(true);
        COMMAND_SUGGESTIONS => CCommandSuggestions::new(
            VarInt(1),
            VarInt(2),
            VarInt(3),
            Box::new([CommandSuggestion::new("stone".into(), Some(text("tip")))]),
        );
        COMMANDS => CCommands::new(command_nodes(), VarInt(0));
        CONTAINER_CLOSE => CCloseContainer::new(VarInt(3));
        CONTAINER_SET_CONTENT => CSetContainerContent::new(
            VarInt(1), VarInt(2), &[stack(), empty()], &stack(),
        );
        CONTAINER_SET_DATA => CSetContainerProperty::new(VarInt(1), 2, 300);
        CONTAINER_SET_SLOT => CSetContainerSlot::new(1, 2, 36, &stack());
        COOKIE_REQUEST => CPlayCookieRequest::new(&"minecraft:cookie".into());
        COOLDOWN => CItemCooldown::new("minecraft:ender_pearl".into(), VarInt(20));
        CUSTOM_CHAT_COMPLETIONS => CCustomChatCompletions::new(VarInt(1), &["one", "two"]);
        CUSTOM_PAYLOAD => CCustomPayload::new("minecraft:brand", b"\x07Pumpkin");
        CUSTOM_REPORT_DETAILS => CPlayCustomReportDetails::new(&[("title", "detail")]);
        DAMAGE_EVENT => CDamageEvent::new(
            ENTITY, VarInt(3), Some(VarInt(8)), None, Some(POSITION),
        );
        DEBUG_BLOCK_VALUE => CDebugBlockValue::new(BLOCK, "name", "value");
        DEBUG_CHUNK_VALUE => CDebugChunkValue::new(Vector2::new(3, -4), "name", "value");
        DEBUG_ENTITY_VALUE => CDebugEntityValue::new(ENTITY, "name", "value");
        DEBUG_EVENT => CDebugEvent::new("name", &[1, 2]);
        DEBUG_SAMPLE => CDebugSample::new(&[1, 2, 3], VarInt(0));
        DELETE_CHAT => CDeleteChat { signature_id: VarInt(3), signature: None };
        DISCONNECT => CPlayDisconnect::new(&hello);
        DISGUISED_CHAT => CDisguisedChatMessage::new(&hello, VarInt(1), &world, Some(&hello));
        ENTITY_EVENT => CEntityStatus::new(7, 3);
        ENTITY_POSITION_SYNC => CEntityPositionSync::new(
            ENTITY, POSITION, DELTA, 90.0, -10.0, 45.0, true,
        );
        EXPLODE => CExplosion::new(POSITION, 3.0, 5, None, explosion_particle(), IdOr::Id(2));
        FORGET_LEVEL_CHUNK => CUnloadChunk::new(-3, 5);
        GAME_EVENT => CGameEvent::new(GameEvent::RainLevelChange, 0.5);
        GAME_RULE_VALUES => CGameRuleValues::new(&[("minecraft:keep_inventory", "true")]);
        GAME_TEST_HIGHLIGHT_POS => CGameTestRelativePos::new(BLOCK, BlockPos::new(3, 4, 5));
        HURT_ANIMATION => CHurtAnimation::new(ENTITY, 45.0);
        INITIALIZE_BORDER => CInitializeWorldBorder::new(
            1.0, 2.0, 100.0, 200.0, VarLong(3000), VarInt(29_999_984), VarInt(5), VarInt(15),
        );
        KEEP_ALIVE => CKeepAlive::new(0x0123_4567_89ab_cdef);
        LEVEL_CHUNK_WITH_LIGHT => CChunkData::new(
            3,
            -4,
            ChunkHeightmaps {
                world_surface: Some(vec![7, 8]),
                motion_blocking: Some(vec![9, 10]),
                motion_blocking_no_leaves: Some(vec![11, 12]),
            },
            &section,
            vec![ChunkBlockEntity::new(0x12, 64, VarInt(1), nbt())],
            light(),
        );
        LEVEL_EVENT => CLevelEvent::new(1000, BLOCK, 0, true);
        LEVEL_PARTICLES => CParticle::new(
            false, true, POSITION, Vector3::new(0.5, 0.0, 0.5), 0.1, 4, VarInt(4), &[],
        );
        LEVEL_PARTICLES => CParticle::new(
            true, false, POSITION, Vector3::new(0.5, 0.0, 0.5), 0.0, 1, VarInt(4), &[],
        );
        LIGHT_UPDATE => CLightUpdate::new(VarInt(3), VarInt(-4), light());
        LOGIN => CLogin::new(
            7,
            true,
            &["minecraft:overworld".into(), "minecraft:the_nether".into()],
            VarInt(20),
            VarInt(10),
            VarInt(8),
            false,
            true,
            false,
            spawn_data(),
            true,
            false,
        );
        LOW_DISK_SPACE_WARNING => CLowDiskSpaceWarning::new();
        MAP_ITEM_DATA => CMapItemData::new(
            VarInt(4),
            2,
            true,
            false,
            Some(&[MapIcon::new(VarInt(1), 5, -6, 3, Some(text("here")))]),
            Some(MapPatch::new(2, 1, 3, 4, &[7, 8])),
        );
        MERCHANT_OFFERS => CMerchantOffers::new(
            VarInt(1),
            vec![MerchantOffer {
                base_cost_a: stack(),
                output: stack(),
                cost_b: Some(stack()),
                reward_exp: true,
                uses: 1,
                max_uses: 12,
                xp: 2,
                special_price: -1,
                price_multiplier: 0.05,
                demand: 3,
            }],
            VarInt(2),
            VarInt(30),
            true,
            false,
        );
        MOUNT_SCREEN_OPEN => COpenMountScreen::new(1, VarInt(15), 7);
        MOVE_ENTITY_POS => CUpdateEntityPos::new(ENTITY, Vector3::new(100, -50, 8), true);
        MOVE_ENTITY_POS_ROT => CUpdateEntityPosRot::new(
            ENTITY, Vector3::new(100, -50, 8), 64, 32, false,
        );
        MOVE_ENTITY_ROT => CUpdateEntityRot::new(ENTITY, 64, 32, true);
        MOVE_MINECART_ALONG_TRACK => CMoveMinecartAlongTrack::new(ENTITY, &[MinecartStep {
            position: POSITION,
            movement: DELTA,
            yaw: 90.0,
            pitch: -10.0,
            weight: 0.5,
        }]);
        MOVE_VEHICLE => CMoveVehicle::new(1.0, 2.0, 3.0, 90.0, -10.0);
        OPEN_BOOK => COpenBook::new(VarInt(1));
        OPEN_SCREEN => COpenScreen::new(VarInt(1), VarInt(2), &hello);
        OPEN_SIGN_EDITOR => COpenSignEditor::new(BLOCK, false);
        PING => CPlayPing::new(42);
        PLAYER_ABILITIES => CPlayerAbilities::new(6, 0.05, 0.1);
        PLAYER_CHAT => CPlayerChatMessage::new(
            VarInt(1),
            UUID,
            VarInt(2),
            Some(vec![9; 256].into_boxed_slice()),
            "hi".into(),
            1000,
            2000,
            Box::new([]),
            Some(text("hi")),
            FilterType::PartiallyFiltered(BitSet::from_u64(0b1010)),
            VarInt(1),
            text("Steve"),
            Some(text("Alex")),
        );
        PLAYER_COMBAT_END => CCombatEnd::new(VarInt(40));
        PLAYER_COMBAT_ENTER => CCombatEnter;
        PLAYER_COMBAT_KILL => CCombatDeath::new(ENTITY, &hello);
        PLAYER_INFO_REMOVE => CRemovePlayerInfo::new(&[UUID]);
        PLAYER_INFO_UPDATE => CPlayerInfoUpdate::new(player_flags, &players);
        PLAYER_LOOK_AT => CPlayerLookAt {
            from_anchor: VarInt(1),
            target_x: 1.0,
            target_y: 2.0,
            target_z: 3.0,
            entity: Some((VarInt(8), VarInt(0))),
        };
        PLAYER_POSITION => CPlayerPosition::new(
            VarInt(3), POSITION, DELTA, 90.0, -10.0, vec![PositionFlag::X, PositionFlag::YRot],
        );
        PLAYER_ROTATION => CPlayerRotation::new(45.0, 10.0);
        PONG_RESPONSE => CPingResponse::new(42);
        POST_EFFECTS => CPostEffects::new(&["minecraft:creeper".to_string()]);
        PROJECTILE_POWER => CProjectilePower::new(ENTITY, 0.5, 0.0, 0.0);
        RECIPE_BOOK_REMOVE => CRecipeBookRemove::new(&[VarInt(3), VarInt(400)]);
        RECIPE_BOOK_SETTINGS => CRecipeBookSettings {
            crafting_open: true,
            crafting_filtering: false,
            furnace_open: false,
            furnace_filtering: true,
            blast_furnace_open: false,
            blast_furnace_filtering: false,
            smoker_open: true,
            smoker_filtering: true,
        };
        REMOVE_ENTITIES => CRemoveEntities::new(&[VarInt(8), VarInt(300)]);
        REMOVE_MOB_EFFECT => CRemoveMobEffect::new(ENTITY, VarInt(3));
        RESET_SCORE => CResetScore::new("Steve".into(), Some("kills".into()));
        RESOURCE_PACK_POP => CRemoveResourcePack::new(Some(&UUID));
        RESOURCE_PACK_PUSH => CAddResourcePack::new(
            &UUID,
            "https://example.com/pack.zip",
            "0123456789abcdef0123456789abcdef01234567",
            true,
            Some(text("Pack")),
        );
        RESPAWN => CRespawn::new(spawn_data(), 3);
        ROTATE_HEAD => CHeadRot::new(ENTITY, 200);
        SECTION_BLOCKS_UPDATE => CMultiBlockUpdate::new(&[
            (BLOCK, Block::STONE.default_state.id),
            (BlockPos::new(2, 65, -2), Block::AIR.default_state.id),
        ]);
        SELECT_ADVANCEMENTS_TAB => CSelectAdvancementsTab::new(Some(
            Identifier::vanilla_static("story/root"),
        ));
        // No icon: core leaves out its length
        SERVER_DATA => CServerData::new(&hello, None);
        SERVER_LINKS => CPlayServerLinks::new(&[
            Link::new(Label::BuiltIn(LinkType::Support), &url),
            Link::new(Label::TextComponent(Box::new(text("site"))), &url),
        ]);
        SET_ACTION_BAR_TEXT => CActionBar::new(&hello);
        SET_BORDER_CENTER => CSetBorderCenter::new(1.0, 2.0);
        SET_BORDER_LERP_SIZE => CSetBorderLerpSize::new(1.0, 2.0, VarLong(3000));
        SET_BORDER_SIZE => CSetBorderSize::new(100.0);
        SET_BORDER_WARNING_DELAY => CSetBorderWarningDelay::new(VarInt(15));
        SET_BORDER_WARNING_DISTANCE => CSetBorderWarningDistance::new(VarInt(5));
        SET_CAMERA => CSetCamera::new(ENTITY);
        SET_CHUNK_CACHE_CENTER => CCenterChunk { chunk_x: VarInt(3), chunk_z: VarInt(-4) };
        SET_CHUNK_CACHE_RADIUS => CSetChunkCacheRadius::new(VarInt(10));
        SET_CURSOR_ITEM => CSetCursorItem::new(&stack());
        SET_DEFAULT_SPAWN_POSITION => CPlayerSpawnPosition::new(
            BLOCK, 90.0, 10.0, "minecraft:overworld".into(),
        );
        SET_DISPLAY_OBJECTIVE => CDisplayObjective::new(
            ScoreboardDisplaySlot::Sidebar, "kills".into(),
        );
        // Shared flags, a byte
        SET_ENTITY_DATA => CSetEntityMetadata::new(ENTITY, Box::new([0, 0, 0x20, 0xff]));
        SET_ENTITY_LINK => CSetEntityLink::new(7, 8, true);
        SET_ENTITY_MOTION => CEntityVelocity::new(ENTITY, DELTA);
        SET_EQUIPMENT => CSetEquipment::new(ENTITY, vec![(0, stack()), (4, empty())]);
        SET_EXPERIENCE => CSetExperience::new(0.5, VarInt(12), VarInt(345));
        SET_HEALTH => CSetHealth::new(18.5, VarInt(17), 2.5);
        SET_HELD_SLOT => CSetSelectedSlot::new(4);
        SET_OBJECTIVE => CUpdateObjectives::new(
            "kills".into(),
            Mode::Add,
            text("Kills"),
            RenderType::Hearts,
            Some(NumberFormat::Fixed(text("n"))),
        );
        SET_OBJECTIVE => CUpdateObjectives::new(
            "kills".into(),
            Mode::Update,
            text("Kills"),
            RenderType::Integer,
            Some(NumberFormat::Blank),
        );
        SET_PASSENGERS => CSetPassengers::new(ENTITY, &[VarInt(8), VarInt(300)]);
        SET_PLAYER_INVENTORY => CSetPlayerInventory::new(VarInt(3), &stack());
        SET_PLAYER_TEAM => CSetPlayerTeam {
            team_name: "red".into(),
            method: TeamMethod::Create,
            parameters: Some(TeamParameters {
                display_name: &hello,
                options: 3,
                nametag_visibility: "hideForOtherTeams",
                collision_rule: "pushOwnTeam",
                color: 12,
                player_prefix: &world,
                player_suffix: &hello,
            }),
            players: Box::new(["Steve".into()]),
        };
        SET_SCORE => CUpdateScore::new(
            "Steve".into(),
            "kills".into(),
            VarInt(300),
            Some(text("S")),
            Some(NumberFormat::Blank),
        );
        SET_SIMULATION_DISTANCE => CSetSimulationDistance::new(VarInt(8));
        SET_SUBTITLE_TEXT => CSubtitle::new(&hello);
        SET_TIME => CUpdateTime::new(1000, 6000, true);
        SET_TITLE_TEXT => CTitleText::new(&hello);
        SET_TITLES_ANIMATION => CTitleAnimation::new(10, 70, 20);
        SHOW_DIALOG => CPlayShowDialog::new(IdOr::Value(DialogNBT::from_nbt(&dialog)));
        SOUND => CSoundEffect::new(
            IdOr::Id(3), SoundCategory::Blocks, &POSITION, 1.0, 0.5, 7,
        );
        SOUND => CSoundEffect::new(
            IdOr::Value(SoundEvent {
                sound_name: "minecraft:custom".into(),
                range: Some(8.0),
            }),
            SoundCategory::Blocks,
            &POSITION,
            1.0,
            0.5,
            7,
        );
        SOUND_ENTITY => CEntitySoundEffect::new(
            IdOr::Id(3), SoundCategory::Hostile, ENTITY, 1.0, 0.5, 42,
        );
        START_CONFIGURATION => CStartConfiguration;
        STOP_SOUND => CStopSound::new(
            Some("minecraft:block.stone.break".into()), Some(SoundCategory::Blocks),
        );
        STORE_COOKIE => CStoreCookie::new(&"minecraft:cookie".into(), &[1, 2, 3]);
        SYSTEM_CHAT => CSystemChatMessage::new(&hello, true);
        TAB_LIST => CTabList::new(&hello, &world);
        TAG_QUERY => CTagQueryResponse::new(VarInt(3), &nbt_bytes());
        TAKE_ITEM_ENTITY => CTakeItemEntity::new(ENTITY, VarInt(8), VarInt(3));
        TELEPORT_ENTITY => CTeleportEntity::new(
            ENTITY, POSITION, DELTA, 90.0, -10.0, &[PositionFlag::X, PositionFlag::YRot], true,
        );
        TEST_INSTANCE_BLOCK_STATUS => CTestInstanceBlockStatus::new(
            text("ok"), Some([1, 2, 3]),
        );
        TICKING_STATE => CTickingState::new(20.0, true);
        TICKING_STEP => CTickingStep::new(VarInt(3));
        TRANSFER => CTransfer::new("example.com", VarInt(25565));
        UPDATE_ADVANCEMENTS => CUpdateAdvancements::new(
            true,
            vec![ADVANCEMENT],
            vec![AdvancementProgressData {
                id: Identifier::vanilla_static("story/root"),
                progress: vec![Criteria {
                    criterion_id: "crafting_table".into(),
                    achieve_date: Some(1000),
                }],
            }],
            vec![Identifier::vanilla_static("story/smelt_iron")],
            true,
        );
        UPDATE_ATTRIBUTES => CUpdateAttributes::new(ENTITY, vec![Property::new(
            VarInt(2),
            0.1,
            vec![AttributeModifier::new("minecraft:sprinting".into(), 0.3, 2)],
        )]);
        UPDATE_MOB_EFFECT => CUpdateMobEffect::new(
            ENTITY, VarInt(3), VarInt(1), VarInt(600), 2,
        );
        // No property sets and no stonecutter recipes
        UPDATE_RECIPES => CUpdateRecipes::new(&[0, 0]);
        UPDATE_TAGS => CUpdateTagsPlay::new(&[RegistryKey::Dialog]);
        WAYPOINT => CWaypoint::new(WaypointOperation::Track, TrackedWaypoint {
            identifier: UUID,
            icon: Some(WaypointIcon { style: None, color: 0x00ff_0000 }),
            target: WaypointTarget::Position(BLOCK),
        });
        WAYPOINT => CWaypoint::new(WaypointOperation::Untrack, TrackedWaypoint::empty(UUID));
    }
    report
}

#[test]
fn every_play_packet_matches_the_older_layout() {
    let report = run_samples();
    let known: BTreeSet<&str> = KNOWN_DEVIATIONS.iter().copied().collect();
    let found: BTreeSet<&str> = report.deviations.keys().copied().collect();

    let mut message = String::new();
    for name in found.difference(&known) {
        let _ = writeln!(message, "{name}\n{}", report.deviations[name]);
    }
    assert!(message.is_empty(), "not the older layout:\n{message}");
    let fixed: Vec<_> = known.difference(&found).collect();
    assert!(fixed.is_empty(), "remove from KNOWN_DEVIATIONS: {fixed:?}");
}

#[test]
fn every_play_packet_has_a_sample() {
    let sampled = run_samples().sampled;
    let unsampled: BTreeSet<i32> = UNSAMPLED.iter().map(|(id, _)| id.current()).collect();
    let missing: BTreeSet<i32> = (0..)
        .take_while(|&id| {
            ids::clientbound_id(ConnectionState::Play, id, CURRENT_MC_VERSION).is_some()
        })
        .filter(|id| !sampled.contains(id))
        .collect();
    assert_eq!(missing, unsampled, "ids without a sample");
}

/// The ids clients with the current layouts get and send untranslated.
#[test]
fn shared_layouts_have_the_current_ids() {
    use ConnectionState::{Config, HandShake, Login, Play, Status};

    for &version in VERSIONS {
        if !shares_current_layouts(version) {
            continue;
        }
        for id in 0..256 {
            for state in [Status, Login, Config, Play] {
                assert_eq!(
                    ids::clientbound_id(state, id, version),
                    ids::clientbound_id(state, id, CURRENT_MC_VERSION)
                );
            }
            for state in [HandShake, Status, Login, Config] {
                assert_eq!(
                    ids::serverbound_to_current(state, id, version),
                    ids::serverbound_to_current(state, id, CURRENT_MC_VERSION)
                );
            }
        }
    }
}
