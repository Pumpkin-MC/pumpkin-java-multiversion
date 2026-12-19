//! Entity data before 1.9: data watcher objects, whose type and id share one byte.

use pumpkin_data::meta_data_type::MetaDataType;
use pumpkin_protocol::ser::{NetworkReadExt, NetworkWriteExt};
use uuid::Uuid;

/// Ends the list.
pub const END: u8 = 0x7F;

const BYTE: u8 = 0;
const SHORT: u8 = 1;
const INT: u8 = 2;
const STRING: u8 = 4;

/// By 26.4 entity name, the client's fields by 26.4 field id.
pub type WatcherFields = &'static [(&'static str, &'static [Option<WatcherField>])];

#[derive(Clone, Copy, Debug)]
pub struct WatcherField {
    /// Type in the upper 3 bits, id in the lower 5.
    pub header: u8,
    pub meaning: WatcherMeaning,
}

/// How the content differs from 1.9's.
#[derive(Clone, Copy, Debug)]
pub enum WatcherMeaning {
    Same,
    /// Without the flags added since, one of which was using an item.
    SharedFlags,
    /// All the other mob flags are newer.
    NoAi,
    /// Below 0 for a baby.
    Age,
    /// The block id, followed by its metadata as the next field.
    CarriedBlock,
    /// Item frames turned by 90 degrees instead of 45.
    QuarterTurns,
    /// Only the cape could be turned off.
    HiddenCape,
}

/// The number in a value written for 1.9.
fn number(serializer: i32, mut value: &[u8]) -> Option<i32> {
    if serializer == MetaDataType::BYTE.id || serializer == MetaDataType::BOOLEAN.id {
        value.get_i8().ok().map(i32::from)
    } else {
        value.get_var_int().ok().map(|value| value.0)
    }
}

fn write_number(header: u8, number: i32, out: &mut Vec<u8>) -> Option<()> {
    out.push(header);
    match header >> 5 {
        BYTE => out.write_i8(number.clamp(i8::MIN.into(), i8::MAX.into()) as i8),
        SHORT => out.write_i16_be(number.clamp(i16::MIN.into(), i16::MAX.into()) as i16),
        _ => out.write_i32_be(number),
    }
    .ok()
}

/// Writes one entry. `value` is already in the format of 1.9.
pub fn write_watched(
    field: WatcherField,
    serializer: i32,
    mut value: &[u8],
    out: &mut Vec<u8>,
) -> Option<()> {
    const SHARED_FLAGS: i32 = 0b10_1111;
    const NO_AI: i32 = 1;
    const CAPE: i32 = 1;
    const HIDDEN_CAPE: i32 = 2;

    let header = field.header;
    if !matches!(header >> 5, BYTE | SHORT | INT) {
        out.push(header);
        if header >> 5 == STRING && serializer == MetaDataType::OPTIONAL_LIVING_ENTITY_REFERENCE.id
        {
            let owner = if value.get_bool().ok()? {
                Uuid::from_slice(value).ok()?.hyphenated().to_string()
            } else {
                String::new()
            };
            return out.write_string(&owner).ok();
        }
        out.extend_from_slice(value);
        return Some(());
    }

    let number = number(serializer, value)?;
    let number = match field.meaning {
        WatcherMeaning::Same => number,
        WatcherMeaning::SharedFlags => number & SHARED_FLAGS,
        WatcherMeaning::NoAi => number & NO_AI,
        WatcherMeaning::Age => -number,
        WatcherMeaning::CarriedBlock => {
            write_number(header, number & 0xFFF, out)?;
            // A byte has type 0
            let metadata = (header & 0x1F) + 1;
            return write_number(metadata, number >> 12, out);
        }
        WatcherMeaning::QuarterTurns => number / 2,
        WatcherMeaning::HiddenCape => {
            if number & CAPE == 0 {
                HIDDEN_CAPE
            } else {
                0
            }
        }
    };
    write_number(header, number, out)
}
