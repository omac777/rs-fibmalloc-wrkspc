//! Probe 4: what relocation information is actually available for a debug test binary.
//!
//! The precision probe measured 30 of 43 scoped names differing from a one-function edit, which is address-shift
//! noise: a call to a function that moved needs a different immediate. Whether the witness can normalise that
//! depends on relocations against `.text` being readable, so read them and report counts and kinds instead of
//! assuming. Skipped when `FIBMUT_ARTIFACT` is unset.

use std::collections::BTreeMap;
use std::path::PathBuf;

use object::{Object, ObjectSection};

#[test]
fn probe_relocations() {
    let Ok(path) = std::env::var("FIBMUT_ARTIFACT") else {
        eprintln!("SKIP: FIBMUT_ARTIFACT not set");
        return;
    };
    let data = std::fs::read(PathBuf::from(&path)).unwrap();
    let file = object::File::parse(&data[..]).unwrap();
    println!("format={:?}", file.format());

    let mut by_section: BTreeMap<String, usize> = BTreeMap::new();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut text_samples: Vec<(u64, String, String, u8, i64)> = Vec::new();
    let mut text_size = 0u64;

    for section in file.sections() {
        let name = section.name().unwrap_or("?").to_string();
        let is_text = name == ".text";
        let mut n = 0usize;
        for (addr, rel) in section.relocations() {
            n += 1;
            let kind = format!("{:?}", rel.kind());
            let target = format!("{:?}", rel.target());
            *kinds.entry(kind.clone()).or_default() += 1;
            if is_text && text_samples.len() < 14 {
                text_samples.push((addr, kind, target, rel.size(), rel.addend()));
            }
        }
        if n > 0 {
            by_section.insert(name, n);
        }
        if is_text {
            text_size = section.size();
        }
    }

    println!("text_size={text_size}");
    println!("--- relocation counts by section ---");
    for (s, n) in &by_section {
        println!("  {s}: {n}");
    }
    println!("--- relocation kinds seen (all sections) ---");
    for (t, n) in &kinds {
        println!("  {t}: {n}");
    }
    println!("--- first .text relocations ---");
    for (addr, kind, target, size, addend) in &text_samples {
        println!("  @{addr:#x} {kind} size={size} addend={addend} target={target}");
    }

    // Dynamic relocations are a separate table; a PIE's text-to-text calls are usually NOT there, which is
    // exactly why the file bytes carry raw immediates. Check rather than assert.
    match file.dynamic_relocations() {
        Some(iter) => {
            let mut dtypes: BTreeMap<String, usize> = BTreeMap::new();
            for (_, rel) in iter {
                *dtypes.entry(format!("{:?}", rel.kind())).or_default() += 1;
            }
            let total: usize = dtypes.values().sum();
            println!("dynamic_relocation_count={total}");
            for (t, n) in &dtypes {
                println!("  dyn {t}: {n}");
            }
        }
        None => println!("dynamic_relocation_count=none"),
    }
}
