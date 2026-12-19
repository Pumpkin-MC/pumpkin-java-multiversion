//! Clientbound mob effect ids, durations and flags.

use pumpkin_protocol::{
    ClientPacket, VarInt,
    java::client::play::{CRemoveMobEffect, CUpdateMobEffect},
    ser::NetworkReadExt,
};
use pumpkin_util::version::JavaMinecraftVersion;

/// The longest duration of clients before 1.19, shown to the player as `**:**`.
const LONGEST_DURATION: i32 = i16::MAX as i32;
const INFINITE_DURATION: i32 = -1;
const SHOW_PARTICLES: i8 = 0x02;

/// How many effects the client knows. New ones were only ever appended.
fn effect_count(version: JavaMinecraftVersion) -> i32 {
    use JavaMinecraftVersion as V;

    match version {
        v if v >= V::V_26_4 => 41,
        v if v >= V::V_1_21_11 => 40,
        v if v >= V::V_1_20_5 => 39,
        v if v >= V::V_1_19 => 33,
        v if v >= V::V_1_14 => 32,
        v if v >= V::V_1_13 => 30,
        v if v >= V::V_1_9 => 27,
        _ => 23,
    }
}

/// The client's id of a 26.4 effect, `None` if the client does not know it. Ids count from 1
/// before 1.20.2.
fn effect_from_current(id: VarInt, version: JavaMinecraftVersion) -> Option<VarInt> {
    if !(0..effect_count(version)).contains(&id.0) {
        return None;
    }
    let first = i32::from(version < JavaMinecraftVersion::V_1_20_2);
    Some(VarInt(id.0 + first))
}

/// Clients before 1.19.4 have no infinite duration and would show it as run out.
fn duration_from_current(duration: VarInt, version: JavaMinecraftVersion) -> VarInt {
    if version >= JavaMinecraftVersion::V_1_19_4 {
        return duration;
    }
    let duration = if duration.0 == INFINITE_DURATION {
        i32::MAX
    } else {
        duration.0
    };
    // Only this exact value hides the countdown before 1.19
    if version < JavaMinecraftVersion::V_1_19 {
        VarInt(duration.min(LONGEST_DURATION))
    } else {
        VarInt(duration)
    }
}

pub fn update_mob_effect_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let entity_id = payload.get_var_int().ok()?;
    let effect_id = effect_from_current(payload.get_var_int().ok()?, version)?;
    let amplifier = payload.get_var_int().ok()?;
    let duration = duration_from_current(payload.get_var_int().ok()?, version);
    let mut flags = payload.get_i8().ok()?;
    if version < JavaMinecraftVersion::V_1_9 {
        // Not a bit set yet, anything but 0 shows the particles
        flags &= SHOW_PARTICLES;
    }
    let mut out = Vec::new();
    CUpdateMobEffect::new(entity_id, effect_id, amplifier, duration, flags)
        .write_packet_data(&mut out, &version)
        .ok()?;
    Some(out)
}

pub fn remove_mob_effect_from_current(
    mut payload: &[u8],
    version: JavaMinecraftVersion,
) -> Option<Vec<u8>> {
    let entity_id = payload.get_var_int().ok()?;
    let effect_id = effect_from_current(payload.get_var_int().ok()?, version)?;
    let mut out = Vec::new();
    CRemoveMobEffect::new(entity_id, effect_id)
        .write_packet_data(&mut out, &version)
        .ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use pumpkin_data::{effect::StatusEffect, packet::CURRENT_MC_VERSION};

    use super::*;

    const ENTITY: u8 = 7;
    const AMBIENT: i8 = 0x01;
    const SHOW_ICON: i8 = 0x04;

    fn update(
        effect: &StatusEffect,
        duration: i32,
        flags: i8,
        version: JavaMinecraftVersion,
    ) -> Option<Vec<u8>> {
        let mut current = Vec::new();
        CUpdateMobEffect::new(
            VarInt(i32::from(ENTITY)),
            VarInt(i32::from(effect.id)),
            VarInt(1),
            VarInt(duration),
            flags,
        )
        .write_packet_data(&mut current, &CURRENT_MC_VERSION)
        .unwrap();
        update_mob_effect_from_current(&current, version)
    }

    fn remove(effect: &StatusEffect, version: JavaMinecraftVersion) -> Option<Vec<u8>> {
        let mut current = Vec::new();
        CRemoveMobEffect::new(VarInt(i32::from(ENTITY)), VarInt(i32::from(effect.id)))
            .write_packet_data(&mut current, &CURRENT_MC_VERSION)
            .unwrap();
        remove_mob_effect_from_current(&current, version)
    }

    #[test]
    fn effects_count_from_one_before_1_20_2() {
        for (version, haste) in [
            (JavaMinecraftVersion::V_1_12_2, 3),
            (JavaMinecraftVersion::V_1_20, 3),
            (JavaMinecraftVersion::V_1_20_2, 2),
            (JavaMinecraftVersion::V_26_3, 2),
        ] {
            let updated = update(&StatusEffect::HASTE, 100, 0, version).unwrap();
            assert_eq!(updated[..2], [ENTITY, haste], "{version:?}");
            let removed = remove(&StatusEffect::HASTE, version).unwrap();
            assert_eq!(removed, [ENTITY, haste], "{version:?}");
        }
    }

    #[test]
    fn every_current_effect_is_counted() {
        let count = i32::try_from(StatusEffect::ALL.len()).unwrap();
        assert_eq!(effect_count(CURRENT_MC_VERSION), count);
    }

    #[test]
    fn effects_the_client_lacks_are_dropped() {
        for (effect, before, since) in [
            (
                &StatusEffect::GLOWING,
                JavaMinecraftVersion::V_1_8,
                JavaMinecraftVersion::V_1_9,
            ),
            (
                &StatusEffect::SLOW_FALLING,
                JavaMinecraftVersion::V_1_12_2,
                JavaMinecraftVersion::V_1_13,
            ),
            (
                &StatusEffect::BAD_OMEN,
                JavaMinecraftVersion::V_1_13_2,
                JavaMinecraftVersion::V_1_14,
            ),
            (
                &StatusEffect::DARKNESS,
                JavaMinecraftVersion::V_1_18_2,
                JavaMinecraftVersion::V_1_19,
            ),
            (
                &StatusEffect::INFESTED,
                JavaMinecraftVersion::V_1_20_3,
                JavaMinecraftVersion::V_1_20_5,
            ),
            (
                &StatusEffect::BREATH_OF_THE_NAUTILUS,
                JavaMinecraftVersion::V_1_21_9,
                JavaMinecraftVersion::V_1_21_11,
            ),
            (
                &StatusEffect::FREEZING,
                JavaMinecraftVersion::V_26_3,
                JavaMinecraftVersion::V_26_4,
            ),
        ] {
            assert_eq!(update(effect, 100, 0, before), None, "{before:?}");
            assert_eq!(remove(effect, before), None, "{before:?}");
            assert!(update(effect, 100, 0, since).is_some(), "{since:?}");
            assert!(remove(effect, since).is_some(), "{since:?}");
        }
    }

    #[test]
    fn durations_fit_the_client() {
        let duration = |duration, version| duration_from_current(VarInt(duration), version).0;

        for version in [
            JavaMinecraftVersion::V_1_7_6,
            JavaMinecraftVersion::V_1_18_2,
        ] {
            assert_eq!(duration(-1, version), 32767);
            assert_eq!(duration(40_000, version), 32767);
            assert_eq!(duration(100, version), 100);
        }
        assert_eq!(duration(-1, JavaMinecraftVersion::V_1_19_3), i32::MAX);
        assert_eq!(duration(40_000, JavaMinecraftVersion::V_1_19_3), 40_000);
        assert_eq!(duration(-1, JavaMinecraftVersion::V_1_19_4), -1);
    }

    #[test]
    fn only_the_particle_flag_shows_particles_in_1_8() {
        let flags = |flags, version| {
            *update(&StatusEffect::HASTE, 100, flags, version)
                .unwrap()
                .last()
                .unwrap()
        };

        let v1_8 = JavaMinecraftVersion::V_1_8;
        assert_eq!(flags(AMBIENT | SHOW_ICON, v1_8), 0);
        assert_ne!(flags(SHOW_PARTICLES | SHOW_ICON, v1_8), 0);
        assert_eq!(flags(AMBIENT | SHOW_ICON, JavaMinecraftVersion::V_1_9), 5);
    }
}
