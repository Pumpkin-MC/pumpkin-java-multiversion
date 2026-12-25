//! PING / PONG for clients before 1.17, which only know container transactions.
//!
//! 1.17 replaced the window-0 container acknowledgement with PING / PONG. Plugins that measure
//! latency (anticheats) still send PING, so an older client gets it as WINDOW_CONFIRMATION with
//! window 0, the id as the action number and `accepted = false`. Vanilla answers an unaccepted
//! window-0 confirmation by echoing it, and that echo goes back to the server as PONG. This is
//! what ViaVersion's 1.17 -> 1.16.4 protocol does.
//!
//! Only ids that fit a short survive the trip, so a PING outside the short range is dropped;
//! ViaVersion answers those itself, which would fake a zero round trip. The echo is turned into a
//! PONG without checking that the id was sent, also like ViaVersion: deciding whether a reply was
//! forged is the listener's job.

use pumpkin_util::version::JavaMinecraftVersion;

use crate::legacy::ids;

/// PING for the client's version: unchanged since 1.17, a window-0 confirmation before.
#[must_use]
pub fn ping_from_current(payload: &[u8], version: JavaMinecraftVersion) -> Option<(i32, Vec<u8>)> {
    let bytes: [u8; 4] = payload.try_into().ok()?;
    if version >= JavaMinecraftVersion::V_1_17 {
        let id = ids::clientbound::play::PING.to_id(version);
        return (id >= 0).then(|| (id, payload.to_vec()));
    }
    let id = i32::from_be_bytes(bytes);
    let action = i16::try_from(id).ok()?;
    let packet_id = ids::clientbound::play::WINDOW_CONFIRMATION.to_id(version);
    if packet_id < 0 {
        return None;
    }
    let mut out = Vec::with_capacity(4);
    out.push(0); // window id: the player's own inventory
    out.extend_from_slice(&action.to_be_bytes());
    out.push(0); // not accepted, so the client echoes it
    Some((packet_id, out))
}

/// Whether `packet_id` is the client's WINDOW_CONFIRMATION, which 26.4 has no id for.
#[must_use]
pub fn is_window_confirmation(packet_id: i32, version: JavaMinecraftVersion) -> bool {
    version < JavaMinecraftVersion::V_1_17
        && packet_id >= 0
        && packet_id == ids::serverbound::play::WINDOW_CONFIRMATION.to_id(version)
}

/// The echo of a window-0 confirmation as PONG; confirmations of other windows are dropped,
/// since 26.4 has no container transactions.
#[must_use]
pub fn window_confirmation_to_current(payload: &[u8]) -> Option<(i32, Vec<u8>)> {
    let [window, high, low, _accepted] = *payload else {
        return None;
    };
    if window != 0 {
        return None;
    }
    let id = i32::from(i16::from_be_bytes([high, low]));
    Some((
        ids::serverbound::play::PONG.current(),
        id.to_be_bytes().to_vec(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEGACY: [JavaMinecraftVersion; 4] = [
        JavaMinecraftVersion::V_1_7_2,
        JavaMinecraftVersion::V_1_8,
        JavaMinecraftVersion::V_1_12_2,
        JavaMinecraftVersion::V_1_16_4,
    ];

    #[test]
    fn ping_becomes_unaccepted_window_zero_confirmation() {
        for version in LEGACY {
            let (id, payload) = ping_from_current(&(-12345i32).to_be_bytes(), version).unwrap();
            assert_eq!(
                id,
                ids::clientbound::play::WINDOW_CONFIRMATION.to_id(version)
            );
            assert_eq!(payload, [0, 0xCF, 0xC7, 0]);
        }
    }

    #[test]
    fn ping_outside_short_range_is_dropped() {
        for version in LEGACY {
            assert_eq!(ping_from_current(&40_000i32.to_be_bytes(), version), None);
            assert_eq!(
                ping_from_current(&(-40_000i32).to_be_bytes(), version),
                None
            );
        }
    }

    #[test]
    fn ping_is_kept_from_1_17() {
        let payload = 7i32.to_be_bytes();
        let (id, out) = ping_from_current(&payload, JavaMinecraftVersion::V_1_17).unwrap();
        assert_eq!(
            id,
            ids::clientbound::play::PING.to_id(JavaMinecraftVersion::V_1_17)
        );
        assert_eq!(out, payload);
    }

    #[test]
    fn echo_round_trips_to_the_pinged_id() {
        for sent in [i32::from(i16::MIN), -12345, -1, 0, 1, i32::from(i16::MAX)] {
            for version in LEGACY {
                let (_, confirmation) = ping_from_current(&sent.to_be_bytes(), version).unwrap();
                // The client echoes window and action with accepted = true
                let echo = [confirmation[0], confirmation[1], confirmation[2], 1];
                let (id, pong) = window_confirmation_to_current(&echo).unwrap();
                assert_eq!(id, ids::serverbound::play::PONG.current());
                assert_eq!(pong, sent.to_be_bytes());
            }
        }
    }

    #[test]
    fn confirmation_of_another_window_is_dropped() {
        assert_eq!(window_confirmation_to_current(&[3, 0, 1, 1]), None);
    }

    #[test]
    fn malformed_transaction_lengths_are_dropped() {
        let packet = [0, 0, 1, 1, 0];
        for len in [0, 1, 2, 3, 5] {
            let payload = &packet[..len];
            assert_eq!(window_confirmation_to_current(payload), None);
            assert_eq!(
                ping_from_current(payload, JavaMinecraftVersion::V_1_8),
                None
            );
            assert_eq!(
                ping_from_current(payload, JavaMinecraftVersion::V_1_17),
                None
            );
        }
    }

    #[test]
    fn window_confirmation_is_recognised_only_before_1_17() {
        for version in LEGACY {
            let id = ids::serverbound::play::WINDOW_CONFIRMATION.to_id(version);
            assert!(is_window_confirmation(id, version));
        }
        assert!(!is_window_confirmation(
            ids::serverbound::play::PONG.to_id(JavaMinecraftVersion::V_1_17),
            JavaMinecraftVersion::V_1_17
        ));
    }
}
