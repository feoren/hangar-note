//! Generates the text keys of `src/i18n.rs` from the English dictionary `i18n/en.json` at the
//! repository root (ADR 0007): one `Key` variant per key and one `Plural` variant per
//! `.one`/`.other` pair, so a key the code names but the dictionaries lack is a compile error,
//! as `MessageKey` makes it a type error in the TypeScript app.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::Write as _;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").ok_or("no manifest dir")?);
    let english = manifest.join("../../i18n/en.json");
    println!("cargo:rerun-if-changed={}", english.display());
    let source = std::fs::read_to_string(&english)
        .map_err(|error| format!("cannot read {}: {error}", english.display()))?;
    let texts: BTreeMap<String, String> = serde_json::from_str(&source)
        .map_err(|error| format!("{} is no flat object of texts: {error}", english.display()))?;

    let mut names = BTreeSet::new();
    let mut keys = Vec::new();
    for (key, text) in &texts {
        let name = variant(key).ok_or_else(|| format!("unusable text key {key:?}"))?;
        if !names.insert(name.clone()) {
            return Err(format!("two text keys give the variant {name}").into());
        }
        keys.push((key.as_str(), name, text.as_str()));
    }
    let plurals: Vec<(&str, String)> = texts
        .keys()
        .filter_map(|key| key.strip_suffix(".one"))
        .filter(|base| texts.contains_key(&format!("{base}.other")))
        .filter_map(|base| variant(base).map(|name| (base, name)))
        .collect();

    let mut variants = String::new();
    let mut all = String::new();
    let mut spelled = String::new();
    for (key, name, text) in &keys {
        writeln!(
            variants,
            "    #[doc = {text:?}]
    {name},"
        )?;
        writeln!(all, "        Key::{name},")?;
        writeln!(spelled, "            Key::{name} => {key:?},")?;
    }
    let mut bases = String::new();
    let mut all_plurals = String::new();
    let mut ones = String::new();
    let mut others = String::new();
    for (base, name) in &plurals {
        writeln!(
            bases,
            "    #[doc = {base:?}]
    {name},"
        )?;
        writeln!(all_plurals, "        Plural::{name},")?;
        writeln!(ones, "            Plural::{name} => Key::{name}One,")?;
        writeln!(others, "            Plural::{name} => Key::{name}Other,")?;
    }
    let (key_count, plural_count) = (keys.len(), plurals.len());
    let out = format!(
        r#"/// A text key of `i18n/en.json`; its doc is the English text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {{
{variants}}}

impl Key {{
    /// Every key, in the order of the variants.
    pub const ALL: [Key; {key_count}] = [
{all}    ];

    /// The key as it is written in the dictionaries.
    pub const fn as_str(self) -> &'static str {{
        match self {{
{spelled}        }}
    }}
}}

/// A text with a number: the base of a `.one`/`.other` pair of keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Plural {{
{bases}}}

impl Plural {{
    /// Every pair, in the order of the variants.
    pub const ALL: [Plural; {plural_count}] = [
{all_plurals}    ];

    /// The form for one thing.
    pub const fn one(self) -> Key {{
        match self {{
{ones}        }}
    }}

    /// The form for every other count.
    pub const fn other(self) -> Key {{
        match self {{
{others}        }}
    }}
}}
"#
    );

    let target =
        PathBuf::from(std::env::var_os("OUT_DIR").ok_or("no out dir")?).join("i18n_keys.rs");
    std::fs::write(target, out)?;
    Ok(())
}

/// `notes.noHits` becomes `NotesNoHits`: every dot separated part with a capital first letter.
/// `None` for a key that would not make an identifier.
fn variant(key: &str) -> Option<String> {
    let mut name = String::new();
    for part in key.split('.') {
        let mut chars = part.chars();
        let first = chars.next()?;
        if !first.is_ascii_alphabetic() {
            return None;
        }
        name.push(first.to_ascii_uppercase());
        for c in chars {
            if !c.is_ascii_alphanumeric() {
                return None;
            }
            name.push(c);
        }
    }
    Some(name)
}
