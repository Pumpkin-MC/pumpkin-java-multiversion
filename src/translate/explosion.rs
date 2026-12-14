//! Explosions: EXPLODE.

use pumpkin_data::particle::Particle;
use pumpkin_protocol::{
    IdOr, SoundEvent, VarInt,
    java::client::play::CExplosion,
    ser::{NetworkReadExt, NetworkWriteExt},
};
use pumpkin_util::{math::vector3::Vector3, version::JavaMinecraftVersion};

use crate::translate::{particle::write_particle, sound::read_sound};

eras! {
    pub enum ExplosionFormat {
        /// Older layouts, written by core without particle options or block particles.
        Core = V_1_7_2,
        /// Radius, block count, knockback and block particles.
        V1_21_9 = V_1_21_9,
        /// Adds the play sound flag.
        V26_3 = V_26_3,
    }
}

fn read_vec3(read: &mut &[u8]) -> Option<Vector3<f64>> {
    Some(Vector3::new(
        read.get_f64_be().ok()?,
        read.get_f64_be().ok()?,
        read.get_f64_be().ok()?,
    ))
}

/// EXPLODE: the client's particle and sound ids. Since 26.4 particle and sound are optional
/// and the knockback is gone; older clients get the vanilla explosion particle and an empty
/// sound in their place, as they always show and play them.
pub fn explode_from_current(mut payload: &[u8], version: JavaMinecraftVersion) -> Option<Vec<u8>> {
    let center = read_vec3(&mut payload)?;
    let radius = payload.get_f32_be().ok()?;
    let block_count = payload.get_i32_be().ok()?;
    let knockback = None;
    let mut particle = Vec::new();
    if payload.get_bool().ok()? {
        write_particle(&mut payload, version, &mut particle)?;
    } else {
        let mut explosion = Vec::new();
        explosion
            .write_var_int(&VarInt(i32::from(Particle::Explosion.to_id())))
            .ok()?;
        write_particle(&mut explosion.as_slice(), version, &mut particle)?;
    }
    let play_sound = payload.get_bool().ok()?;
    let sound = if play_sound {
        read_sound(&mut payload, version)?
    } else {
        IdOr::Value(SoundEvent {
            sound_name: "intentionally_empty".into(),
            range: None,
        })
    };

    let block_particle_count = payload.get_var_int().ok()?;
    let mut block_particles = Vec::new();
    block_particles.write_var_int(&block_particle_count).ok()?;
    for _ in 0..block_particle_count.0 {
        write_particle(&mut payload, version, &mut block_particles)?;
        block_particles
            .write_f32_be(payload.get_f32_be().ok()?)
            .ok()?; // scaling
        block_particles
            .write_f32_be(payload.get_f32_be().ok()?)
            .ok()?; // speed
        block_particles
            .write_var_int(&payload.get_var_int().ok()?)
            .ok()?; // weight
    }

    if ExplosionFormat::of(version) == ExplosionFormat::Core {
        let particle_id = (&mut particle.as_slice()).get_var_int().ok()?;
        return super::legacy_bytes(
            &CExplosion {
                center,
                radius,
                block_count,
                knockback,
                particle: particle_id,
                sound,
                block_particles_pool_size: VarInt(0),
            },
            version,
        );
    }
    let mut out = Vec::new();
    for value in [center.x, center.y, center.z] {
        out.write_f64_be(value).ok()?;
    }
    out.write_f32_be(radius).ok()?;
    out.write_i32_be(block_count).ok()?;
    out.write_option(&knockback, |w, k| {
        w.write_f64_be(k.x)?;
        w.write_f64_be(k.y)?;
        w.write_f64_be(k.z)
    })
    .ok()?;
    out.extend_from_slice(&particle);
    sound
        .write(&mut out, |w, e| {
            w.write_string(&e.sound_name)?;
            w.write_option(&e.range, |w, r| w.write_f32_be(*r))
        })
        .ok()?;
    out.extend_from_slice(&block_particles);
    if ExplosionFormat::of(version) == ExplosionFormat::V26_3 {
        out.write_bool(play_sound).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use crate::legacy::LegacyWrite;
    use pumpkin_data::particle::Particle;
    use pumpkin_protocol::ClientPacket;

    use crate::remap::{
        particle_id_remap::remap_particle_id_for_version,
        sound_id_remap::remap_sound_id_for_version,
    };

    use super::*;

    #[test]
    fn explode_carries_no_knockback_or_play_sound_flag() {
        let version = JavaMinecraftVersion::V_1_21_11;
        let particle = Particle::ExplosionEmitter.to_id();
        let packet = |particle: u16, sound: u16| CExplosion {
            center: Vector3::new(1.0, 2.0, 3.0),
            radius: 4.0,
            block_count: 12,
            // 26.4 sends knockback as entity motion instead
            knockback: None,
            particle: VarInt(i32::from(particle)),
            sound: IdOr::Id(sound),
            block_particles_pool_size: VarInt(0),
        };
        let mut current = Vec::new();
        packet(particle, 300)
            .write_packet_data(&mut current, &pumpkin_data::packet::CURRENT_MC_VERSION)
            .unwrap();
        let mut expected = Vec::new();
        packet(
            remap_particle_id_for_version(particle, version),
            remap_sound_id_for_version(300, version),
        )
        .write_legacy(&mut expected, &version)
        .unwrap();
        assert_eq!(explode_from_current(&current, version), Some(expected));
    }
}
