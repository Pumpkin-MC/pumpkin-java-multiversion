//! Packet id tables for `src/legacy/ids.rs`, from `assets/packet_ids`.
//!
//! `versions.toml` lists every version, oldest first; `<direction>/<state>.toml` lists each
//! packet's id per version, written only where it changes. Older versions never change. The
//! current version must match core's `packets.json`; when core moves to a new version, run a
//! build with `PUMPKIN_PACKET_IDS_APPEND=<version folder>` to add core's ids for it. A packet
//! core renamed then shows up as a new row next to its old one, which ends in `-1`: merge them
//! into one row under the new name and list the old name in `aliases`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use serde_json::Value;

pub const DIR: &str = "assets/packet_ids";

/// Folder name of the version core moved to, e.g. `26_4`.
pub const APPEND_ENV: &str = "PUMPKIN_PACKET_IDS_APPEND";

const VERSIONS_HEADER: &str =
    "# Every supported Java version, oldest first. The last one is the current version.\n";

const STATE_HEADER: &str = "\
# Each packet lists the versions its id changed in; an id holds until the next listed
# version, -1 where the packet doesn't exist. `aliases`: other names for the packet's
# constant, such as its names before a rename.
";

const DIRECTIONS: [&str; 2] = ["serverbound", "clientbound"];

/// Connection states in the order of the generated lookup tables.
const STATES: [&str; 5] = ["handshake", "status", "login", "config", "play"];

/// `(direction, state, name)` of a packet, indexes into [`DIRECTIONS`] and [`STATES`].
type Key = (usize, usize, String);

#[derive(Default)]
struct Packet {
    /// The id in every version, `-1` where the version doesn't have the packet.
    ids: Vec<i16>,
    aliases: Vec<String>,
}

struct Table {
    versions: Vec<String>,
    packets: BTreeMap<Key, Packet>,
}

/// Generated Rust for `src/legacy/ids.rs`. Checks the current version against core's packet ids,
/// and adds core's ids as a new version first when [`APPEND_ENV`] is set.
pub fn generate(core_packets: &str) -> String {
    let mut table = read_table();
    let core = read_core(&fs::read_to_string(core_packets).unwrap());
    if let Ok(version) = std::env::var(APPEND_ENV) {
        append(&mut table, version, &core);
        write_table(&table);
    }
    let shared = shared_ids(&table);
    assert!(
        shared.is_empty(),
        "{DIR}: packets share a wire id in one version: {shared:?}"
    );
    let missing = missing_ids(&table);
    assert!(
        missing.is_empty(),
        "{DIR}: no packet has these wire ids: {missing:?}"
    );
    let stale = stale_ids(&table, &core);
    assert!(
        stale.is_empty(),
        "{DIR} does not match {core_packets} for {stale:?}. If core moved to a new version, \
         build once with {APPEND_ENV}=<version folder> to add it."
    );
    code(&table)
}

fn index(list: &[&str], name: &str) -> usize {
    list.iter()
        .position(|item| *item == name)
        .unwrap_or_else(|| panic!("unknown direction or state `{name}`"))
}

fn state_path(direction: usize, state: usize) -> String {
    format!("{DIR}/{}/{}.toml", DIRECTIONS[direction], STATES[state])
}

fn read_toml(path: &str) -> toml::Table {
    fs::read_to_string(path)
        .unwrap()
        .parse()
        .unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn read_table() -> Table {
    let versions: Vec<String> = read_toml(&format!("{DIR}/versions.toml"))["versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|version| version.as_str().unwrap().to_owned())
        .collect();
    let mut packets = BTreeMap::new();
    for direction in 0..DIRECTIONS.len() {
        for state in 0..STATES.len() {
            let path = state_path(direction, state);
            if !Path::new(&path).exists() {
                continue;
            }
            for (name, fields) in read_toml(&path) {
                let packet = read_packet(&versions, fields.as_table().unwrap())
                    .unwrap_or_else(|error| panic!("{path}: {name}: {error}"));
                packets.insert((direction, state, name), packet);
            }
        }
    }
    Table { versions, packets }
}

fn read_packet(versions: &[String], fields: &toml::Table) -> Result<Packet, String> {
    let mut packet = Packet::default();
    let mut changes = BTreeMap::new();
    for (key, value) in fields {
        match key.as_str() {
            "aliases" => {
                for alias in value.as_array().ok_or("`aliases` is not a list")? {
                    let alias = alias.as_str().ok_or("an alias is not a string")?;
                    packet.aliases.push(alias.to_owned());
                }
            }
            version => {
                let column = versions
                    .iter()
                    .position(|known| known == version)
                    .ok_or_else(|| format!("unknown version `{version}`"))?;
                let id = value.as_integer().ok_or("an id is not a number")?;
                let id = i16::try_from(id).map_err(|_| "an id does not fit i16")?;
                changes.insert(column, id);
            }
        }
    }
    let mut id = -1;
    packet.ids = (0..versions.len())
        .map(|column| {
            id = changes.get(&column).copied().unwrap_or(id);
            id
        })
        .collect();
    Ok(packet)
}

fn write_table(table: &Table) {
    let mut versions = String::from(VERSIONS_HEADER);
    versions.push_str("versions = [\n");
    for version in &table.versions {
        let _ = writeln!(versions, "    \"{version}\",");
    }
    versions.push_str("]\n");
    fs::write(format!("{DIR}/versions.toml"), versions).unwrap();

    for direction in 0..DIRECTIONS.len() {
        for state in 0..STATES.len() {
            let mut out = String::from(STATE_HEADER);
            let mut any = false;
            for ((_, _, name), packet) in table
                .packets
                .iter()
                .filter(|((d, s, _), _)| *d == direction && *s == state)
            {
                any = true;
                let _ = write!(out, "\n[{name}]\n");
                if !packet.aliases.is_empty() {
                    let aliases: Vec<String> = packet
                        .aliases
                        .iter()
                        .map(|alias| format!("\"{alias}\""))
                        .collect();
                    let _ = writeln!(out, "aliases = [{}]", aliases.join(", "));
                }
                let mut previous = -1;
                for (version, &id) in table.versions.iter().zip(&packet.ids) {
                    if id != previous {
                        let _ = writeln!(out, "{version} = {id}");
                        previous = id;
                    }
                }
            }
            if any {
                let path = state_path(direction, state);
                fs::create_dir_all(Path::new(&path).parent().unwrap()).unwrap();
                fs::write(path, out).unwrap();
            }
        }
    }
}

/// Core's `packets.json` as packet to id.
fn read_core(content: &str) -> BTreeMap<Key, i16> {
    let json: Value = serde_json::from_str(content).unwrap();
    let mut ids = BTreeMap::new();
    for (direction, direction_name) in DIRECTIONS.iter().enumerate() {
        for (state, packets) in json[direction_name].as_object().unwrap() {
            let state = index(&STATES, state);
            for (name, id) in packets.as_object().unwrap() {
                let name = name.replace(['/', '-'], "_").to_uppercase();
                let id = i16::try_from(id.as_i64().unwrap()).unwrap();
                ids.insert((direction, state, name), id);
            }
        }
    }
    ids
}

fn append(table: &mut Table, version: String, core: &BTreeMap<Key, i16>) {
    assert!(
        !table.versions.contains(&version),
        "{DIR} already has {version}"
    );
    table.versions.push(version);
    let columns = table.versions.len();
    for (key, packet) in &mut table.packets {
        packet.ids.push(core.get(key).copied().unwrap_or(-1));
    }
    for (key, &id) in core {
        table.packets.entry(key.clone()).or_insert_with(|| {
            let mut ids = vec![-1; columns];
            ids[columns - 1] = id;
            Packet {
                ids,
                ..Packet::default()
            }
        });
    }
}

/// Packets whose current id differs from core's.
fn stale_ids(table: &Table, core: &BTreeMap<Key, i16>) -> Vec<String> {
    let current = |key: &Key| {
        table
            .packets
            .get(key)
            .and_then(|packet| packet.ids.last().copied())
            .unwrap_or(-1)
    };
    let mut keys: Vec<&Key> = table.packets.keys().chain(core.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter(|key| current(key) != core.get(*key).copied().unwrap_or(-1))
        .map(|(direction, state, name)| {
            format!("{} {} {name}", DIRECTIONS[*direction], STATES[*state])
        })
        .collect()
}

/// Packets that share an id with another packet of the same direction and state in one version.
/// Every row counts, including those the current version no longer has.
fn shared_ids(table: &Table) -> Vec<String> {
    let mut seen: BTreeMap<(usize, usize, usize, i16), &str> = BTreeMap::new();
    let mut shared = Vec::new();
    for ((direction, state, name), packet) in &table.packets {
        for (column, &id) in packet.ids.iter().enumerate() {
            if id == -1 {
                continue;
            }
            if let Some(other) = seen.insert((*direction, *state, column, id), name) {
                shared.push(format!(
                    "{} {} {}: {other} and {name} as {id}",
                    DIRECTIONS[*direction], STATES[*state], table.versions[column]
                ));
            }
        }
    }
    shared
}

/// Ids below a version's highest one that no packet has. Every version numbers its packets
/// without gaps, so one is missing or has a wrong id.
fn missing_ids(table: &Table) -> Vec<String> {
    let mut missing = Vec::new();
    for (direction, direction_name) in DIRECTIONS.iter().enumerate() {
        for (state, state_name) in STATES.iter().enumerate() {
            for (column, version) in table.versions.iter().enumerate() {
                let ids: BTreeSet<i16> = state_packets(table, direction, state)
                    .map(|(_, packet)| packet.ids[column])
                    .filter(|&id| id != -1)
                    .collect();
                let end = ids.last().map_or(0, |id| id + 1);
                for id in (0..end).filter(|id| !ids.contains(id)) {
                    missing.push(format!("{direction_name} {state_name} {version}: {id}"));
                }
            }
        }
    }
    missing
}

fn ids_literal(ids: &[i16]) -> String {
    let ids: Vec<String> = ids.iter().map(i16::to_string).collect();
    format!("[{}]", ids.join(", "))
}

/// The packets of one direction and state, by name.
fn state_packets(
    table: &Table,
    direction: usize,
    state: usize,
) -> impl Iterator<Item = (&String, &Packet)> {
    table
        .packets
        .iter()
        .filter(move |((d, s, _), _)| *d == direction && *s == state)
        .map(|((_, _, name), packet)| (name, packet))
}

fn code(table: &Table) -> String {
    let versions = table.versions.len();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "/// Number of version columns, oldest first; the last one is the current version.\n\
         pub const VERSIONS: usize = {versions};\n\
         /// A packet's id in every version, `-1` where the version doesn't have it.\n\
         #[derive(Clone, Copy, Debug, PartialEq, Eq)]\n\
         pub struct PacketId(pub [i16; VERSIONS]);"
    );
    for (direction, direction_name) in DIRECTIONS.iter().enumerate() {
        let _ = writeln!(out, "pub mod {direction_name} {{");
        for (state, state_name) in STATES.iter().enumerate() {
            let _ = writeln!(out, "pub mod {state_name} {{");
            for (name, packet) in state_packets(table, direction, state) {
                let _ = writeln!(
                    out,
                    "pub const {name}: super::super::PacketId = super::super::PacketId({});",
                    ids_literal(&packet.ids)
                );
                for alias in &packet.aliases {
                    let _ = writeln!(out, "pub const {alias}: super::super::PacketId = {name};");
                }
            }
            out.push_str("}\n");
        }
        out.push_str("}\n");
    }
    let serverbound = lookup_tables(table, 0, "SERVERBOUND");
    let clientbound = lookup_tables(table, 1, "CLIENTBOUND");
    out.push_str(&serverbound.0);
    out.push_str(&clientbound.0);
    let _ = writeln!(
        out,
        "/// Client id to current id, per state and version.\n\
         pub(super) static SERVERBOUND_TO_CURRENT: [[&[i16]; VERSIONS]; 5] = [{}];\n\
         /// Current id to client id, per state and version.\n\
         pub(super) static CLIENTBOUND_FROM_CURRENT: [[&[i16]; VERSIONS]; 5] = [{}];",
        serverbound.1, clientbound.1
    );
    out
}

/// Dense id tables per state and version, identical ones emitted once: the statics and the
/// per-state array of references to them.
fn lookup_tables(table: &Table, direction: usize, prefix: &str) -> (String, String) {
    let serverbound = direction == 0;
    let versions = table.versions.len();
    let current = versions - 1;
    let mut unique: Vec<Vec<i16>> = Vec::new();
    let mut per_state = Vec::new();
    for state in 0..STATES.len() {
        let mut per_version = Vec::new();
        for column in 0..versions {
            let mut ids = Vec::<i16>::new();
            // `shared_ids` guarantees one packet per key
            for (_, packet) in state_packets(table, direction, state) {
                let (current_id, client_id) = (packet.ids[current], packet.ids[column]);
                if current_id == -1 || client_id == -1 {
                    continue;
                }
                if serverbound {
                    set(&mut ids, client_id, current_id);
                } else {
                    set(&mut ids, current_id, client_id);
                }
            }
            let index = unique
                .iter()
                .position(|known| *known == ids)
                .unwrap_or_else(|| {
                    unique.push(ids);
                    unique.len() - 1
                });
            per_version.push(format!("&{prefix}_{index}"));
        }
        per_state.push(format!("[{}]", per_version.join(", ")));
    }
    let mut statics = String::new();
    for (index, ids) in unique.iter().enumerate() {
        let _ = writeln!(
            statics,
            "static {prefix}_{index}: [i16; {}] = {};",
            ids.len(),
            ids_literal(ids)
        );
    }
    (statics, per_state.join(", "))
}

fn set(ids: &mut Vec<i16>, key: i16, value: i16) {
    let key = usize::try_from(key).unwrap();
    if ids.len() <= key {
        ids.resize(key + 1, -1);
    }
    ids[key] = value;
}
