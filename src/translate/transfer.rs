//! TRANSFER, in configuration and play.

use pumpkin_protocol::ser::{NetworkReadExt, NetworkReadSliceExt, NetworkWriteExt};
use pumpkin_util::version::JavaMinecraftVersion;

/// TRANSFER: 26.4 adds a map of properties for the target server. Older clients only get the
/// host and port.
pub fn transfer_from_current(mut payload: &[u8], version: JavaMinecraftVersion) -> Option<Vec<u8>> {
    if version >= JavaMinecraftVersion::V_26_4 {
        return Some(payload.to_vec());
    }
    let host = payload.get_str_borrowed().ok()?;
    let port = payload.get_var_int().ok()?;
    let mut out = Vec::new();
    out.write_string(host).ok()?;
    out.write_var_int(&port).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use pumpkin_protocol::{ClientPacket, java::client::play::CTransfer};

    use super::*;

    #[test]
    fn older_clients_get_host_and_port_only() {
        let packet = CTransfer::new("example.org", pumpkin_protocol::VarInt(25565));
        let mut current = Vec::new();
        packet
            .write_packet_data(&mut current, &pumpkin_data::packet::CURRENT_MC_VERSION)
            .unwrap();
        let mut expected = Vec::new();
        packet
            .write_packet_data(&mut expected, &JavaMinecraftVersion::V_26_3)
            .unwrap();
        assert_ne!(current, expected);
        assert_eq!(
            transfer_from_current(&current, JavaMinecraftVersion::V_26_3),
            Some(expected)
        );
    }
}
