//! Payload translation between 26.4 and older clients, one file per encoding step.
//!
//! [`PacketTranslator`](crate::packet::translator::PacketTranslator) runs the steps. Only what its
//! callers need besides is public: the packets sent along with a chunk or the join, and the state
//! kept per viewer.

use crate::legacy::LegacyWrite;
use pumpkin_protocol::ServerPacket;
use pumpkin_util::version::JavaMinecraftVersion;

/// A component's encoding eras. Each variant starts at its version and lasts until the next
/// one, so versions where the component did not change share a variant. `of` is the only
/// version comparison; versions before the first start use the first variant.
macro_rules! eras {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $($(#[$variant_meta:meta])* $variant:ident = $start:ident),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        $vis enum $name {
            $($(#[$variant_meta])* $variant),+
        }

        impl $name {
            #[must_use]
            #[allow(unused_assignments)]
            $vis fn of(version: ::pumpkin_util::version::JavaMinecraftVersion) -> Self {
                let mut era = [$(Self::$variant),+][0];
                $(
                    if version >= ::pumpkin_util::version::JavaMinecraftVersion::$start {
                        era = Self::$variant;
                    }
                )+
                era
            }
        }
    };
}

pub(crate) mod advancement;
pub(crate) mod animation;
pub(crate) mod attribute;
pub(crate) mod biome;
pub(crate) mod block;
pub(crate) mod chat;
pub(crate) mod chat_message;
pub mod chunk;
pub(crate) mod commands;
pub(crate) mod effect;
pub(crate) mod entity;
pub mod entity_data;
pub(crate) mod explosion;
pub(crate) mod game_event;
pub(crate) mod inventory;
pub(crate) mod item;
pub(crate) mod light;
pub(crate) mod login;
pub(crate) mod menu;
pub(crate) mod movement;
pub(crate) mod nbt;
pub(crate) mod palette;
pub(crate) mod particle;
pub(crate) mod player_info;
pub(crate) mod player_spawn;
pub(crate) mod plugin_message;
pub(crate) mod recipe;
pub(crate) mod registry;
pub(crate) mod resource_pack;
pub(crate) mod serverbound;
pub(crate) mod sound;
pub(crate) mod suggestion;
pub mod tags;
pub(crate) mod team;
pub(crate) mod time;
pub(crate) mod transaction;
pub(crate) mod transfer;

/// Reads `P` as 26.4 and writes it for `version`.
pub(crate) fn reencode_current<'a, P: ServerPacket<'a> + LegacyWrite>(
    mut payload: &'a [u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    legacy_bytes(
        &P::read(&mut payload, &pumpkin_data::packet::CURRENT_MC_VERSION).ok()?,
        version,
    )
}

/// `packet` in `version`'s layout.
pub(crate) fn legacy_bytes(
    packet: &impl LegacyWrite,
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    packet.write_legacy(&mut out, &version).ok()?;
    Some(out)
}

/// Bits needed to index `count` entries (vanilla `Mth.ceillog2`).
pub(crate) const fn ceil_log2(count: u32) -> u8 {
    if count <= 1 {
        0
    } else {
        (32 - (count - 1).leading_zeros()) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::{chunk::ChunkFormat, registry::DatapackVersion};
    use pumpkin_util::version::JavaMinecraftVersion as V;

    #[test]
    fn eras_cover_ranges() {
        assert_eq!(ChunkFormat::of(V::V_1_7_2), ChunkFormat::V1_7);
        assert_eq!(ChunkFormat::of(V::V_1_8), ChunkFormat::V1_8);
        assert_eq!(ChunkFormat::of(V::V_1_16_4), ChunkFormat::V1_9);
        assert_eq!(ChunkFormat::of(V::V_1_17), ChunkFormat::V1_9);
        assert_eq!(ChunkFormat::of(V::V_1_17_1), ChunkFormat::V1_9);
        assert_eq!(ChunkFormat::of(V::V_1_18), ChunkFormat::V1_18);
        assert_eq!(ChunkFormat::of(V::V_1_21_4), ChunkFormat::V1_18);
        assert_eq!(ChunkFormat::of(V::V_1_21_11), ChunkFormat::V1_21_6);
        assert_eq!(ChunkFormat::of(V::V_26_4), ChunkFormat::V26_1);
        // Eras may span releases: 1.19.3 still has the registries of 1.19.1
        assert_eq!(DatapackVersion::of(V::V_1_19_3), DatapackVersion::V1_19_1);
        assert_eq!(DatapackVersion::of(V::V_1_19_4), DatapackVersion::V1_19_4);
        assert_eq!(DatapackVersion::of(V::Unknown), DatapackVersion::V26_4);
    }
}
