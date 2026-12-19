//! Id tables from the ViaBackwards and ViaRewind mappings in `assets/`.
//!
//! Each mapping file maps one version's ids to the next older version's. Chained from the current
//! version down, they give a table from the current version's ids to every older version's.
//! [`older_blocks`] fills in the steps below 1.12, which Via has no block and item tables for.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::fs;

use super::older_blocks;
use pumpkin_nbt::{Nbt, compound::NbtCompound, deserializer::NbtReadHelperJava};

/// The mapping folders, searched in order.
pub const DIRS: [&str; 2] = ["assets/viabackwards/data", "assets/viarewind/data"];

/// The version the newest mapping file maps from: core's version, whose ids the server sends.
const SOURCE: &str = "V_26_4";

/// The items each version added.
pub const ITEM_VERSIONS: &str = "assets/item_versions.toml";

/// One mapping file, newest first: `(file, version, protocol versions)`. The file maps the next
/// newer version's ids to `version`'s, which every listed protocol version shares.
const CHAIN: &[(&str, &str, &[&str])] = &[
    ("26.4to26.3", "V_26_3", &["V_26_3"]),
    ("26.3to26.2", "V_26_2", &["V_26_2"]),
    ("26.2to26.1", "V_26_1", &["V_26_1"]),
    ("26.1to1.21.11", "V_1_21_11", &["V_1_21_11"]),
    ("1.21.11to1.21.9", "V_1_21_9", &["V_1_21_9"]),
    ("1.21.9to1.21.7", "V_1_21_7", &["V_1_21_7"]),
    ("1.21.7to1.21.6", "V_1_21_6", &["V_1_21_6"]),
    ("1.21.6to1.21.5", "V_1_21_5", &["V_1_21_5"]),
    ("1.21.5to1.21.4", "V_1_21_4", &["V_1_21_4"]),
    ("1.21.4to1.21.2", "V_1_21_2", &["V_1_21_2"]),
    ("1.21.2to1.21", "V_1_21", &["V_1_21"]),
    ("1.21to1.20.5", "V_1_20_5", &["V_1_20_5"]),
    ("1.20.5to1.20.3", "V_1_20_3", &["V_1_20_3"]),
    ("1.20.3to1.20.2", "V_1_20_2", &["V_1_20_2"]),
    ("1.20.2to1.20", "V_1_20", &["V_1_20"]),
    ("1.20to1.19.4", "V_1_19_4", &["V_1_19_4"]),
    ("1.19.4to1.19.3", "V_1_19_3", &["V_1_19_3"]),
    ("1.19.3to1.19", "V_1_19", &["V_1_19", "V_1_19_1"]),
    ("1.19to1.18", "V_1_18", &["V_1_18", "V_1_18_2"]),
    ("1.18to1.17", "V_1_17", &["V_1_17", "V_1_17_1"]),
    (
        "1.17to1.16.2",
        "V_1_16_2",
        &["V_1_16_2", "V_1_16_3", "V_1_16_4"],
    ),
    ("1.16.2to1.16", "V_1_16", &["V_1_16", "V_1_16_1"]),
    ("1.16to1.15", "V_1_15", &["V_1_15", "V_1_15_1", "V_1_15_2"]),
    (
        "1.15to1.14",
        "V_1_14",
        &["V_1_14", "V_1_14_1", "V_1_14_2", "V_1_14_3", "V_1_14_4"],
    ),
    ("1.14to1.13.2", "V_1_13_2", &["V_1_13_2"]),
    ("1.13.2to1.13", "V_1_13", &["V_1_13", "V_1_13_1"]),
    ("1.13to1.12", "V_1_12", &["V_1_12", "V_1_12_1", "V_1_12_2"]),
    ("1.12to1.11", "V_1_11", &["V_1_11", "V_1_11_1"]),
    ("1.11to1.10", "V_1_10", &["V_1_10"]),
    (
        "1.10to1.9.4",
        "V_1_9",
        &["V_1_9", "V_1_9_1", "V_1_9_2", "V_1_9_3"],
    ),
    ("1.9.4to1.8", "V_1_8", &["V_1_8"]),
    ("1.8to1.7.10", "V_1_7_6", &["V_1_7_2", "V_1_7_6"]),
];

/// The oldest version with block tags, where the block id chain ends.
const OLDEST_BLOCK_TAGS: &str = "V_1_13";

/// Integer type of a remap table.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ty {
    U8,
    U16,
    U32,
}

impl Ty {
    const fn name(self) -> &'static str {
        match self {
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
        }
    }

    /// The id as a table index.
    fn index(self, arg: &str) -> String {
        match self {
            Self::U8 | Self::U16 => format!("usize::from({arg})"),
            Self::U32 => format!("{arg} as usize"),
        }
    }
}

/// A remap module: `{name}_remap` with `remap_{name}_for_version`, built from the `section` of
/// every mapping file.
struct Remap {
    name: &'static str,
    section: &'static str,
    ty: Ty,
    /// Replaces an id the older version doesn't have.
    unmapped: u32,
    /// Result for an id past the end of the next step's table; `None` keeps the id.
    chain_miss: Option<u32>,
    /// Result for an id past the end of the final table; `None` keeps the id.
    lookup_miss: Option<u32>,
    /// Also generate `remap_{name}_from_version`, older ids back to the current ones.
    reverse: Option<Reverse>,
}

/// What an older id becomes when several current ids map to it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reverse {
    /// The entry the older version has if that is known, else the lowest.
    Best,
    /// `0`, like an id without a current one.
    Unambiguous,
}

impl Remap {
    const fn new(name: &'static str, section: &'static str, ty: Ty) -> Self {
        Self {
            name,
            section,
            ty,
            unmapped: 0,
            chain_miss: None,
            lookup_miss: None,
            reverse: None,
        }
    }

    /// An unknown id becomes `0`, the first entry of the older registry, along the chain.
    const fn zero_on_chain_miss(mut self) -> Self {
        self.chain_miss = Some(0);
        self
    }

    const fn zero_on_miss(mut self) -> Self {
        self.chain_miss = Some(0);
        self.lookup_miss = Some(0);
        self
    }

    const fn reverse(mut self) -> Self {
        self.reverse = Some(Reverse::Best);
        self
    }

    const fn unambiguous_reverse(mut self) -> Self {
        self.reverse = Some(Reverse::Unambiguous);
        self
    }
}

const REMAPS: &[Remap] = &[
    Remap {
        // `5` is the brigadier string argument, the fallback for argument types an older client
        // doesn't know.
        unmapped: 5,
        chain_miss: Some(5),
        lookup_miss: Some(5),
        ..Remap::new("argument_type_id", "argumenttypes", Ty::U32)
    },
    Remap::new("attribute_id", "attributes", Ty::U32),
    Remap::new("block_entity_type_id", "blockentities", Ty::U32),
    Remap::new("block_state", "blockstates", Ty::U16).zero_on_miss(),
    Remap::new("custom_stat_id", "statistics", Ty::U32),
    Remap::new("data_component_type_id", "data_component_type", Ty::U32).reverse(),
    Remap::new("entity_id", "entities", Ty::U16)
        .zero_on_miss()
        .unambiguous_reverse(),
    Remap::new("item_id", "items", Ty::U16)
        .zero_on_chain_miss()
        .reverse(),
    Remap::new("menu_id", "menus", Ty::U8).zero_on_chain_miss(),
    Remap::new("painting_variant_id", "paintings", Ty::U32),
    Remap::new("particle_id", "particles", Ty::U16).zero_on_chain_miss(),
    Remap::new("slot_display_id", "slot_displays", Ty::U32),
    Remap::new("sound_id", "sounds", Ty::U16)
        .zero_on_chain_miss()
        .unambiguous_reverse(),
];

/// Every current item by id: its name and the oldest of [`CHAIN`]'s versions with it, `None`
/// when only the current version has it.
struct ItemVersions(Vec<(String, Option<usize>)>);

impl ItemVersions {
    /// From [`ITEM_VERSIONS`] and core's `items.json`.
    fn load(core_items: &str) -> Self {
        let items: HashMap<String, serde_json::Value> =
            serde_json::from_str(&fs::read_to_string(core_items).unwrap()).unwrap();
        let added: BTreeMap<String, Vec<String>> =
            toml::from_str(&fs::read_to_string(ITEM_VERSIONS).unwrap())
                .unwrap_or_else(|error| panic!("{ITEM_VERSIONS}: {error}"));
        let id = |item: &serde_json::Value| item["id"].as_u64().unwrap() as usize;
        let mut result = vec![(String::new(), Some(CHAIN.len() - 1)); items.len()];
        for (name, item) in &items {
            result[id(item)].0.clone_from(name);
        }
        for (version, names) in &added {
            let version = format!("V_{version}");
            let step = CHAIN.iter().position(|(_, known, _)| *known == version);
            assert!(
                step.is_some() || version == SOURCE,
                "{ITEM_VERSIONS}: unknown version {version}"
            );
            for name in names {
                let item = items
                    .get(name)
                    .unwrap_or_else(|| panic!("{ITEM_VERSIONS}: core has no item {name}"));
                result[id(item)].1 = step;
            }
        }
        Self(result)
    }

    /// Whether the version of `step` has the item.
    fn has(&self, item: usize, step: usize) -> bool {
        self.0[item].1 >= Some(step)
    }

    /// Every item id a version has belongs to exactly one item it knows. Otherwise items are
    /// missing in [`ITEM_VERSIONS`] or listed for the wrong version.
    fn check(&self, step: usize, table: &[u32]) {
        let mut known = BTreeMap::<u32, Vec<&str>>::new();
        for (item, &older) in table.iter().enumerate().filter(|(_, older)| **older != 0) {
            let known = known.entry(older).or_default();
            if self.has(item, step) {
                known.push(&self.0[item].0);
            }
        }
        known.retain(|_, items| items.len() != 1);
        assert!(
            known.is_empty(),
            "{ITEM_VERSIONS}: not exactly one current item for these ids of {}: {known:?}",
            CHAIN[step].1
        );
    }
}

/// The mapping files of [`CHAIN`], in its order.
pub struct Mappings(Vec<NbtCompound>);

impl Mappings {
    pub fn load() -> Self {
        Self(
            CHAIN
                .iter()
                .map(|(file, _, _)| {
                    let path = DIRS
                        .iter()
                        .map(|dir| format!("{dir}/mappings-{file}.nbt"))
                        .find(|path| fs::exists(path).unwrap_or(false))
                        .unwrap_or_else(|| panic!("mappings-{file}.nbt not found in {DIRS:?}"));
                    println!("cargo:rerun-if-changed={path}");
                    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
                    Nbt::read(&mut NbtReadHelperJava::new(std::io::Cursor::new(bytes)))
                        .unwrap_or_else(|e| panic!("{path}: {e:?}"))
                        .root_tag
                })
                .collect(),
        )
    }

    /// Every step's `section`, `None` where the file leaves it unchanged.
    fn steps(&self, section: &str) -> impl Iterator<Item = Option<Ids>> {
        self.0.iter().zip(CHAIN).map(move |(nbt, (file, _, _))| {
            nbt.get_compound(section)
                .map(|compound| Ids::read(compound, &format!("{file} {section}")))
        })
    }

    /// The remap modules, as one file of `pub mod {name}_remap`.
    pub fn remap_modules(&self, core_items: &str) -> String {
        let items = ItemVersions::load(core_items);
        let mut out = String::from("/* Generated by build.rs from the Via mappings. */\n");
        for remap in REMAPS {
            self.remap_module(remap, &items, &mut out);
        }
        out
    }

    fn remap_module(&self, remap: &Remap, items: &ItemVersions, out: &mut String) {
        let Remap { name, ty, .. } = *remap;
        let prefix = name.to_uppercase();
        let tables = self.chained(remap);
        let _ = writeln!(
            out,
            "pub mod {name}_remap {{\nuse pumpkin_util::version::JavaMinecraftVersion;"
        );
        let mut forward = Vec::new();
        for ((_, version, versions), table) in CHAIN.iter().zip(&tables) {
            let Some(table) = table else { continue };
            let ident = format!("{prefix}_REMAP_{SOURCE}_TO_{version}");
            let _ = writeln!(out, "pub static {ident}: &[{}] = &{table:?};", ty.name());
            forward.push((*versions, ident));
        }
        let lookup_miss = remap
            .lookup_miss
            .map_or("id".to_owned(), |miss| miss.to_string());
        remap_fn(
            out,
            &format!("remap_{name}_for_version"),
            ty,
            &forward,
            &lookup_miss,
        );

        if let Some(rule) = remap.reverse {
            let size = tables
                .iter()
                .flatten()
                .flatten()
                .max()
                .map_or(0, |&max| max + 1);
            let mut backward = Vec::new();
            let is_item = remap.section == "items";
            let before_flattening = CHAIN
                .iter()
                .position(|(_, version, _)| *version == "V_1_12")
                .unwrap();
            for (step, ((_, version, versions), table)) in CHAIN.iter().zip(&tables).enumerate() {
                let Some(table) = table else { continue };
                // Before 1.13 spawn eggs, and in Via's table boats, share one id
                if is_item && step < before_flattening {
                    items.check(step, table);
                }
                // Below 1.12 an item is only known if it did not get a replacement since
                let kept = |id: usize| {
                    step <= before_flattening
                        || tables[before_flattening]
                            .as_ref()
                            .is_none_or(|flattened| flattened[id] == table[id])
                };
                let known = |id| !is_item || items.has(id, step) && kept(id);
                let back = match rule {
                    Reverse::Best => reverse(table, size as usize, known),
                    Reverse::Unambiguous => reverse_unambiguous(table, size as usize),
                };
                let ident = format!("{prefix}_REMAP_{version}_TO_{SOURCE}");
                let _ = writeln!(out, "pub static {ident}: &[{}] = &{back:?};", ty.name(),);
                backward.push((*versions, ident));
            }
            remap_fn(
                out,
                &format!("remap_{name}_from_version"),
                ty,
                &backward,
                match rule {
                    Reverse::Best => "id",
                    Reverse::Unambiguous => "0",
                },
            );
        }
        let _ = writeln!(out, "}}");
    }

    /// The current version's ids to each older version's, `None` where no step changed any.
    fn chained(&self, remap: &Remap) -> Vec<Option<Vec<u32>>> {
        let mut composed: Option<Vec<u32>> = None;
        let is_item = remap.section == "items";
        let packed = is_item || remap.section == "blockstates";
        self.steps(remap.section)
            .zip(CHAIN)
            .map(|(step, (_, version, _))| {
                if let Some(step) = step {
                    let step = step.values(remap);
                    composed = Some(match composed.take() {
                        None => step,
                        Some(prev) => prev
                            .into_iter()
                            .map(|id| {
                                step.get(id as usize)
                                    .copied()
                                    .unwrap_or(remap.chain_miss.unwrap_or(id))
                            })
                            .collect(),
                    });
                }
                if packed && let Some(composed) = &mut composed {
                    for id in composed {
                        *id = older_blocks::downgrade(*id, version, is_item);
                    }
                }
                composed.clone()
            })
            .collect()
    }

    /// Block ids, [`SOURCE`]'s to each version's down to 1.13, `-1` where the version has
    /// no such block. Tags translate per block, so they need the plain block ids.
    pub fn block_id_tables(&self) -> String {
        let mut out = String::from("/* Generated by build.rs from the Via mappings. */\n");
        let chain = CHAIN
            .iter()
            .position(|(_, version, _)| *version == OLDEST_BLOCK_TAGS)
            .map_or(CHAIN.len(), |oldest| oldest + 1);
        let mut composed: Option<Vec<i32>> = None;
        for ((_, version, _), step) in CHAIN[..chain].iter().zip(self.steps("blocks")) {
            if let Some(Ids::Changed(step)) = step {
                composed = Some(match composed {
                    None => step,
                    Some(prev) => prev
                        .iter()
                        .map(|&id| {
                            usize::try_from(id)
                                .ok()
                                .and_then(|id| step.get(id).copied())
                                .unwrap_or(-1)
                        })
                        .collect(),
                });
            }
            let _ = match &composed {
                Some(table) => writeln!(
                    out,
                    "static BLOCK_IDS_{version}: Option<&[i32]> = Some(&{table:?});"
                ),
                None => writeln!(out, "static BLOCK_IDS_{version}: Option<&[i32]> = None;"),
            };
        }
        out.push_str(
            "/// Block id tables by the version they map to, oldest first.\n\
             static BLOCK_IDS: &[(pumpkin_util::version::JavaMinecraftVersion, Option<&[i32]>)] = &[",
        );
        for (_, version, _) in CHAIN[..chain].iter().rev() {
            let _ = write!(
                out,
                "(pumpkin_util::version::JavaMinecraftVersion::{version}, BLOCK_IDS_{version}),"
            );
        }
        out.push_str("];\n");
        out
    }
}

/// `pub fn {name}(id, version)`: the table of `version`'s group, or the id unchanged.
fn remap_fn(out: &mut String, name: &str, ty: Ty, tables: &[(&[&str], String)], miss: &str) {
    let ty_name = ty.name();
    let index = ty.index("id");
    let _ = writeln!(
        out,
        "#[must_use]\npub fn {name}(id: {ty_name}, version: JavaMinecraftVersion) -> {ty_name} {{\n\
         match version {{"
    );
    for (versions, ident) in tables {
        let pattern = versions
            .iter()
            .map(|version| format!("JavaMinecraftVersion::{version}"))
            .collect::<Vec<_>>()
            .join(" | ");
        let _ = writeln!(
            out,
            "{pattern} => {ident}.get({index}).copied().unwrap_or({miss}),"
        );
    }
    let _ = writeln!(out, "_ => id,\n}}\n}}");
}

/// Older ids back to the current ones. Via maps an entry the older version lacks to a similar
/// one, so several current ids can share an older id: the one the older version has (`known`)
/// wins, then the lowest.
fn reverse(table: &[u32], size: usize, known: impl Fn(usize) -> bool) -> Vec<u32> {
    let mut result = vec![0; size];
    for pass in [true, false] {
        for (current, &older) in table.iter().enumerate() {
            let older = older as usize;
            if older != 0 && older < size && result[older] == 0 && known(current) == pass {
                result[older] = current as u32;
            }
        }
    }
    result
}

/// Older ids back to the current ones, `0` for those several current ids share.
fn reverse_unambiguous(table: &[u32], size: usize) -> Vec<u32> {
    let mut result = vec![None; size];
    for (current, &older) in table.iter().enumerate() {
        result[older as usize] = match result[older as usize] {
            None => Some(current as u32),
            Some(_) => Some(0),
        };
    }
    result[0] = None;
    result.into_iter().map(Option::unwrap_or_default).collect()
}

/// A mapping section: newer id -> older id, `-1` where the older version has none.
enum Ids {
    Identity(usize),
    Changed(Vec<i32>),
}

impl Ids {
    /// Decodes Via's compact formats: direct, shifts, changes and identity.
    fn read(section: &NbtCompound, at: &str) -> Self {
        let size = || {
            section
                .get_int("size")
                .unwrap_or_else(|| panic!("{at}: no size")) as usize
        };
        let ids = match section
            .get_byte("id")
            .unwrap_or_else(|| panic!("{at}: no strategy"))
        {
            // Direct
            0 => {
                if let Some(values) = section.get_int_array("val") {
                    values.to_vec()
                } else {
                    let bytes = byte_array(section, at);
                    let mut read = bytes.as_slice();
                    let size = section.get_int("size").map_or_else(
                        || {
                            section
                                .get_int("mappedSize")
                                .unwrap_or_else(|| panic!("{at}: no mappedSize"))
                                as usize
                        },
                        |size| size as usize,
                    );
                    let mut prev = 0;
                    (0..size)
                        .map(|index| {
                            prev += read_zigzag(&mut read)
                                .unwrap_or_else(|| panic!("{at}: truncated at entry {index}"));
                            prev
                        })
                        .collect()
                }
            }
            // Shifts: runs of consecutive ids starting at `at` move to `to`.
            1 => {
                let shifts = match (section.get_int_array("at"), section.get_int_array("to")) {
                    (Some(at), Some(to)) => at.iter().copied().zip(to.iter().copied()).collect(),
                    _ => at_value_pairs(&byte_array(section, at), at),
                };
                let size = size();
                let mut ids: Vec<i32> = (0..size as i32).collect();
                for (i, &(from, to)) in shifts.iter().enumerate() {
                    let end = shifts.get(i + 1).map_or(size as i32, |next| next.0);
                    for (offset, id) in (from..end).enumerate() {
                        ids[id as usize] = to + offset as i32;
                    }
                }
                ids
            }
            // Changes: single ids, all others unchanged unless `nofill`.
            2 => {
                let changes = match (section.get_int_array("at"), section.get_int_array("val")) {
                    (Some(at), Some(val)) => at.iter().copied().zip(val.iter().copied()).collect(),
                    _ => at_value_pairs(&byte_array(section, at), at),
                };
                let size = size();
                let mut ids: Vec<i32> = if section.get("nofill").is_none() {
                    (0..size as i32).collect()
                } else {
                    vec![-1; size]
                };
                for (id, value) in changes {
                    ids[id as usize] = value;
                }
                ids
            }
            3 => return Self::Identity(size()),
            strategy => panic!("{at}: unknown strategy {strategy}"),
        };
        Self::Changed(ids)
    }

    /// The step as a remap table: unknown ids become `remap.unmapped`.
    ///
    /// Items before 1.13 are `id << 4 | damage`. Only spawn eggs are `id << 16 | egg`, with
    /// Via's own number for the egg; they become a plain egg.
    fn values(self, remap: &Remap) -> Vec<u32> {
        match self {
            Self::Identity(size) => (0..size as u32).collect(),
            Self::Changed(ids) => ids
                .into_iter()
                .map(|id| match u32::try_from(id) {
                    Err(_) => remap.unmapped,
                    Ok(id) if remap.ty == Ty::U16 && id > 0xFFFF => id >> 16 << 4,
                    Ok(id) => id,
                })
                .collect(),
        }
    }
}

fn byte_array(section: &NbtCompound, at: &str) -> Vec<u8> {
    section
        .get_byte_array("val")
        .unwrap_or_else(|| panic!("{at}: no val"))
        .iter()
        .map(|&b| b as u8)
        .collect()
}

fn read_var_int(bytes: &mut &[u8]) -> Option<i32> {
    let mut result = 0i32;
    for shift in 0..5 {
        let (&b, rest) = bytes.split_first()?;
        *bytes = rest;
        result |= i32::from(b & 0x7F) << (7 * shift);
        if b & 0x80 == 0 {
            return Some(result);
        }
    }
    None
}

fn read_zigzag(bytes: &mut &[u8]) -> Option<i32> {
    let value = read_var_int(bytes)? as u32;
    Some((value >> 1) as i32 ^ -((value & 1) as i32))
}

/// Delta coded `(at, value)` pairs of the compact shift and change strategies. The stream may
/// only end after a complete pair.
fn at_value_pairs(bytes: &[u8], label: &str) -> Vec<(i32, i32)> {
    let mut read = bytes;
    let (mut at, mut value) = (-1, 0);
    let mut pairs = Vec::new();
    while !read.is_empty() {
        let pair = pairs.len();
        at += 1 + read_var_int(&mut read)
            .unwrap_or_else(|| panic!("{label}: truncated index of pair {pair}"));
        value +=
            read_zigzag(&mut read).unwrap_or_else(|| panic!("{label}: no value for pair {pair}"));
        pairs.push((at, value));
    }
    pairs
}
