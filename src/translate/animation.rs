//! Entity animations: ANIMATE and SWING_ANIMATION.

use crate::legacy::{LegacyPacket, ids};
use pumpkin_protocol::{
    VarInt,
    java::client::play::CSwingArm,
    ser::{NetworkReadExt, NetworkWriteExt},
};
use pumpkin_util::version::JavaMinecraftVersion;

/// ANIMATE: 26.3 renumbered the animations left after moving the swings out.
pub fn animate_from_current(mut payload: &[u8], version: JavaMinecraftVersion) -> Option<Vec<u8>> {
    if version >= JavaMinecraftVersion::V_26_3 {
        return Some(payload.to_vec());
    }
    let entity_id = payload.get_var_int().ok()?;
    let animation = match payload.get_u8().ok()? {
        0 => 2, // Leave bed
        1 => 4, // Critical effect
        2 => 5, // Magic critical effect
        other => other,
    };
    let mut out = Vec::new();
    out.write_var_int(&entity_id).ok()?;
    out.write_u8(animation).ok()?;
    Some(out)
}

/// SWING_ANIMATION (26.3), as `(client packet id, payload)`: an ANIMATE swing for older clients.
pub fn swing_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<(i32, Vec<u8>)> {
    let swing = ids::clientbound::play::SWING_ANIMATION.to_id(version);
    if swing != -1 {
        return Some((swing, payload.to_vec()));
    }
    let entity_id = payload.get_var_int().ok()?;
    let off_hand = payload.get_var_int().ok()? != VarInt(0);
    Some((
        CSwingArm::legacy_id(version)?,
        super::legacy_bytes(&CSwingArm::new(entity_id, off_hand), version)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_26_3_keeps_its_animations_and_swing() {
        let version = JavaMinecraftVersion::V_26_3;
        // Entity 5, critical effect
        assert_eq!(animate_from_current(&[5, 1], version), Some(vec![5, 1]));
        assert_eq!(
            animate_from_current(&[5, 1], JavaMinecraftVersion::V_1_21_11),
            Some(vec![5, 4])
        );
        let swing = [5, 1];
        assert_eq!(
            swing_from_current(&swing, version),
            Some((
                ids::clientbound::play::SWING_ANIMATION.to_id(version),
                swing.to_vec()
            ))
        );
    }
}
