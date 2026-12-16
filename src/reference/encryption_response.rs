//! Pre-26.3 encodings from `pumpkin-protocol`'s `java/server/login/encryption_response.rs`.

use super::ReferenceWrite;
use pumpkin_protocol::ClientPacket;
use pumpkin_protocol::java::server::login::SEncryptionResponse;
use pumpkin_util::version::JavaMinecraftVersion;

impl ReferenceWrite for SEncryptionResponse {
    fn write_legacy(
        &self,
        mut write: impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), pumpkin_protocol::ser::WritingError> {
        use pumpkin_protocol::ser::NetworkWriteExt;
        let Self::Rsa {
            shared_secret,
            verify_token,
        } = self
        else {
            return self.write_packet_data(write, version);
        };
        if *version <= JavaMinecraftVersion::V_1_7_6 {
            write.write_i16_be(shared_secret.len() as i16)?;
            write.write_all(shared_secret)?;
            write.write_i16_be(verify_token.len() as i16)?;
            write.write_all(verify_token)?;
            return Ok(());
        }
        write.write_var_int(&pumpkin_protocol::VarInt(shared_secret.len() as i32))?;
        write.write_all(shared_secret)?;
        if version >= &JavaMinecraftVersion::V_1_19 && version < &JavaMinecraftVersion::V_1_19_3 {
            write.write_bool(true)?;
        }
        write.write_var_int(&pumpkin_protocol::VarInt(verify_token.len() as i32))?;
        write.write_all(verify_token)?;
        Ok(())
    }
}
