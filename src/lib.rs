pub mod legacy;
pub mod packet;
#[cfg(test)]
mod reference;
pub mod remap;
pub mod tag;
pub mod translate;

use pumpkin_plugin_api::{
    Context, EventRef, Plugin, PluginMetadata, Server,
    events::{
        EventHandler, EventKind, EventPriority, JavaConnectionPacketReceivedEvent,
        JavaConnectionPacketSentEvent, PacketReceivedEvent, PacketSentEvent, PlayerLeaveEvent,
    },
    events_wit::RawPacket,
    player::Player,
    register_plugin,
};

use crate::legacy::ids;
use crate::packet::shares_current_layouts;
use crate::packet::translator::{PacketTranslator, from_wasm_java_version, to_wasm_java_version};
use crate::translate::{chunk, entity_data, suggestion, tags};
use pumpkin_data::packet::CURRENT_MC_VERSION;
use pumpkin_util::version::JavaMinecraftVersion;

/// Oldest client with chunks, player info and entity data translated.
const OLDEST_SUPPORTED: JavaMinecraftVersion = JavaMinecraftVersion::V_1_7_2;

/// The multi-version plugin allowing Minecraft Java clients across versions (1.7.2 - 26.4)
/// to connect to a Pumpkin 26.4.1 server.
pub struct MultiVersionPlugin;

impl Plugin for MultiVersionPlugin {
    fn new() -> Self {
        Self
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: "pumpkin-java-multiversion".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            authors: vec!["Pumpkin Developer".into()],
            description: "Multi-version Java Edition protocol translation plugin for Pumpkin."
                .into(),
            dependencies: vec![],
            permissions: vec![],
        }
    }

    async fn on_load(&self, context: Context) -> Result<(), String> {
        tracing::info!("Loading Pumpkin Java Multi-Version Plugin...");

        let versions: Vec<_> = crate::legacy::KNOWN_VERSIONS
            .iter()
            .filter(|&&version| version >= OLDEST_SUPPORTED && version != CURRENT_MC_VERSION)
            .map(|&version| to_wasm_java_version(version))
            .collect();
        context.register_java_versions(&versions);

        // Highest for incoming, Lowest for outgoing
        context.register_event_handler::<PacketReceivedEvent, _>(
            PacketReceivedHandler,
            EventPriority::Highest,
            true,
        );

        context.register_event_handler::<PacketSentEvent, _>(
            PacketSentHandler,
            EventPriority::Lowest,
            true,
        );

        // Before play (status / login / config) there is no player, only the connection.
        context.register_event_handler::<JavaConnectionPacketReceivedEvent, _>(
            JavaConnectionPacketReceivedHandler,
            EventPriority::Highest,
            true,
        );
        context.register_event_handler::<JavaConnectionPacketSentEvent, _>(
            JavaConnectionPacketSentHandler,
            EventPriority::Lowest,
            true,
        );

        context.register_event_handler::<PlayerLeaveEvent, _>(
            PlayerLeaveHandler,
            EventPriority::Lowest,
            false,
        );

        tracing::info!(
            "Pumpkin Java Multi-Version Plugin enabled! Supporting {OLDEST_SUPPORTED}-{CURRENT_MC_VERSION}"
        );
        Ok(())
    }

    async fn on_unload(&self, _context: Context) -> Result<(), String> {
        tracing::info!("Unloading Pumpkin Java Multi-Version Plugin");
        Ok(())
    }
}

/// Handles incoming packets from clients and translates them if the client is on an older version.
struct PacketReceivedHandler;

impl EventHandler<PacketReceivedEvent> for PacketReceivedHandler {
    async fn handle(&self, server: Server, event: EventRef<'_, PacketReceivedEvent>) {
        translate_event(&event, |event| translate_received(&server, event));
    }
}

/// Rewrites a serverbound play packet of an older client; false when nothing changed.
fn translate_received(server: &Server, event: &mut PacketReceivedEvent) -> bool {
    if let Some(java_player) = event.player.as_java() {
        let version = from_wasm_java_version(java_player.get_version());
        if version == CURRENT_MC_VERSION {
            return false;
        }
        if let Some(word) =
            PacketTranslator::completed_chat_word(event.packet_id, &event.raw_payload, version)
        {
            let names = server.get_all_players().into_iter().map(|p| p.get_name());
            if let Some(payload) = suggestion::names_response(word, names)
                && let Some(packet_id) = PacketTranslator::translate_clientbound_packet_id(
                    ids::clientbound::play::COMMAND_SUGGESTIONS.current(),
                    version,
                )
            {
                java_player.send_raw_packet(packet_id, &payload);
            }
            event.cancelled = true;
            return true;
        }
        // An id with no current counterpart would reach the wrong handler
        match PacketTranslator::translate_incoming_packet(
            event.packet_id,
            &event.raw_payload,
            version,
            || (event.player.get_yaw(), event.player.get_pitch()),
        ) {
            Some((new_id, new_payload)) => {
                event.packet_id = new_id;
                event.raw_payload = new_payload;
            }
            None => event.cancelled = true,
        }
        return true;
    }
    false
}

/// Handles outgoing packets to clients and translates them to match the client's expected version.
struct PacketSentHandler;

impl EventHandler<PacketSentEvent> for PacketSentHandler {
    async fn handle(&self, _server: Server, event: EventRef<'_, PacketSentEvent>) {
        translate_event(&event, translate_sent);
    }
}

/// Rewrites a clientbound play packet for an older client; false when nothing changed.
fn translate_sent(event: &mut PacketSentEvent) -> bool {
    if let Some(java_player) = event.player.as_java() {
        let version = from_wasm_java_version(java_player.get_version());
        if shares_current_layouts(version) {
            return false;
        }
        let is_join = event.packet_id == ids::clientbound::play::LOGIN.current();
        let viewer = viewer(&event.player);
        if is_join && !event.cancelled {
            entity_data::join_viewer(viewer);
        }
        // Versions below 1.18 want light as its own packet; chunk::chunk_from_current only
        // produces the chunk half, so keep the original payload to build it separately.
        let chunk_payload = (!event.cancelled
            && event.packet_id == ids::clientbound::play::LEVEL_CHUNK_WITH_LIGHT.current())
        .then(|| event.raw_payload.clone());
        // A later listener can undo cancellation. Translate the primary packet even
        // then, but leave viewer state and extra packets alone while cancelled.
        match entity_data::for_packet(viewer, event.cancelled, || {
            PacketTranslator::translate_outgoing_packet(
                event.packet_id,
                &event.raw_payload,
                version,
            )
        }) {
            Some((new_id, new_payload)) => {
                event.packet_id = new_id;
                event.raw_payload = new_payload;
            }
            None => event.cancelled = true,
        }
        if is_join
            && !event.cancelled
            && let Some(payload) = tags::join_tags(version)
            && let Some(packet_id) = PacketTranslator::translate_clientbound_packet_id(
                ids::clientbound::play::UPDATE_TAGS.current(),
                version,
            )
        {
            event.extra_packets.push(RawPacket { packet_id, payload });
        }
        if !event.cancelled
            && let Some(original) = chunk_payload
            && let Some(light_payload) = chunk::light_from_current(&original, version)
            && let Some(packet_id) = PacketTranslator::translate_clientbound_packet_id(
                ids::clientbound::play::LIGHT_UPDATE.current(),
                version,
            )
        {
            event.extra_packets.push(RawPacket {
                packet_id,
                payload: light_payload,
            });
        }
        return true;
    }
    false
}

/// Reads the event once, translates it and writes it back only when it changed.
fn translate_event<E: EventKind>(event: &EventRef<'_, E>, translate: impl FnOnce(&mut E) -> bool) {
    let Ok(mut data) = event.get() else {
        return;
    };
    if translate(&mut data) && event.set(data).is_err() {
        tracing::warn!("Translated packet could not be written back to the event");
    }
}

/// Key of the client's per-connection translation state.
fn viewer(player: &Player) -> u128 {
    let id = player.get_id();
    (u128::from(id.high) << 64) | u128::from(id.low)
}

/// Drops the translation state of a leaving client.
struct PlayerLeaveHandler;

impl EventHandler<PlayerLeaveEvent> for PlayerLeaveHandler {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerLeaveEvent>) {
        if let Ok(event) = event.get() {
            entity_data::forget_viewer(viewer(&event.player));
        }
    }
}

/// Translates incoming pre-play packets from older clients to 26.4.
struct JavaConnectionPacketReceivedHandler;

impl EventHandler<JavaConnectionPacketReceivedEvent> for JavaConnectionPacketReceivedHandler {
    async fn handle(
        &self,
        _server: Server,
        event: EventRef<'_, JavaConnectionPacketReceivedEvent>,
    ) {
        translate_event(&event, translate_connection_received);
    }
}

/// Rewrites a serverbound pre-play packet of an older client; false when nothing changed.
fn translate_connection_received(event: &mut JavaConnectionPacketReceivedEvent) -> bool {
    let version = from_wasm_java_version(event.version);
    if shares_current_layouts(version) {
        return false;
    }
    match PacketTranslator::translate_connection_incoming(
        event.state,
        event.packet_id,
        &event.raw_payload,
        version,
    ) {
        Some((new_id, new_payload)) => {
            event.packet_id = new_id;
            event.raw_payload = new_payload;
        }
        None => event.cancelled = true,
    }
    true
}

/// Translates outgoing pre-play 26.4 packets to the client's id and payload.
struct JavaConnectionPacketSentHandler;

impl EventHandler<JavaConnectionPacketSentEvent> for JavaConnectionPacketSentHandler {
    async fn handle(&self, _server: Server, event: EventRef<'_, JavaConnectionPacketSentEvent>) {
        translate_event(&event, translate_connection_sent);
    }
}

/// Rewrites a clientbound pre-play packet for an older client; false when nothing changed.
fn translate_connection_sent(event: &mut JavaConnectionPacketSentEvent) -> bool {
    let version = from_wasm_java_version(event.version);
    if shares_current_layouts(version) {
        return false;
    }
    match PacketTranslator::translate_connection_outgoing(
        event.state,
        event.packet_id,
        &event.raw_payload,
        version,
    ) {
        Some((client_id, payload)) => {
            event.packet_id = client_id;
            event.raw_payload = payload;
        }
        None => event.cancelled = true,
    }
    true
}

register_plugin!(MultiVersionPlugin);
