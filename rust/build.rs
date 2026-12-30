//! Puts the icon, the manifest and the name into the program, in the format Windows' linker reads. No tools needed.
use std::{env, fs, path::Path};

fn main() {
    let (icon, manifest) = ("app.ico", "app.manifest");
    println!("cargo::rerun-if-changed={icon}");
    println!("cargo::rerun-if-changed={manifest}");
    println!("cargo::rerun-if-changed=build.rs");
    assert!(env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc"), "Build with Rust's normal Windows toolchain: rustup default stable-x86_64-pc-windows-msvc");

    let mut out = vec![];
    add(&mut out, 0, 0, &[]); // the format starts with an empty one
    let icon = fs::read(icon).unwrap();
    let count = icon[4] as usize;
    let mut group = icon[..6].to_vec();
    for i in 0..count {
        // In a file each picture is found by its place; in a program, by its number.
        let entry = &icon[6 + i * 16..][..16];
        let number = |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().unwrap()) as usize;
        group.extend(&entry[..12]);
        group.extend((i as u16 + 1).to_le_bytes());
        add(&mut out, 3, i as u16 + 1, &icon[number(12)..][..number(8)]);
    }
    add(&mut out, 14, 1, &group);
    add(&mut out, 24, 1, &fs::read(manifest).unwrap());
    add(&mut out, 16, 1, &version());
    let file = Path::new(&env::var("OUT_DIR").unwrap()).join("app.res");
    fs::write(&file, out).unwrap();
    println!("cargo::rustc-link-arg-bins={}", file.display());
    // Windows' own libraries only from System32. Otherwise a fake one next to the program, in Downloads for example, would run as part of it.
    println!("cargo::rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    // That doesn't cover what those libraries need themselves: wevtapi brings bcrypt along, before `main` can say where from.
    // So all that Windows doesn't already hold in memory (its KnownDLLs) load at their first use, after `main` has said it.
    for library in ["cfgmgr32", "dwmapi", "gdiplus", "iphlpapi", "rstrtmgr", "setupapi", "uiautomationcore", "uxtheme", "version", "wevtapi"] {
        println!("cargo::rustc-link-arg-bins=/DELAYLOAD:{library}.dll");
    }
    println!("cargo::rustc-link-arg-bins=delayimp.lib");
}

fn add(out: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    let flags: u32 = if kind == 0 { 0 } else { 0x0409_1030 }; // language and memory flags
    for number in [data.len() as u32, 32, 0xFFFF | (kind as u32) << 16, 0xFFFF | (name as u32) << 16, 0, flags, 0, 0] {
        out.extend(number.to_le_bytes());
    }
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

/// What Windows shows in Task Manager and in the file's properties.
fn version() -> Vec<u8> {
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let part = |name: &str| env::var(name).unwrap().parse::<u32>().unwrap();
    let (high, low) = (part("CARGO_PKG_VERSION_MAJOR") << 16 | part("CARGO_PKG_VERSION_MINOR"), part("CARGO_PKG_VERSION_PATCH") << 16);
    let fixed: Vec<u8> = [0xFEEF04BD, 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1, 0, 0, 0].iter().flat_map(|n: &u32| n.to_le_bytes()).collect();
    let texts = [
        ("FileDescription", "PortHolder"),
        ("ProductName", "PortHolder"),
        ("FileVersion", &version),
        ("ProductVersion", &version),
        ("CompanyName", "Affan Jamal"),
        ("LegalCopyright", "Copyright (c) 2026 Affan Jamal. MIT License."),
    ];
    let texts: Vec<u8> = texts.iter().fold(vec![], |all, (name, value)| {
        let value: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        join(all, &block(name, &value, value.len() / 2, 1, &[]))
    });
    let strings = block("StringFileInfo", &[], 0, 1, &block("040904b0", &[], 0, 1, &texts));
    let languages = block("VarFileInfo", &[], 0, 1, &block("Translation", &[0x09, 0x04, 0xB0, 0x04], 4, 0, &[]));
    block("VS_VERSION_INFO", &fixed, fixed.len(), 0, &join(strings, &languages))
}

fn join(mut all: Vec<u8>, next: &[u8]) -> Vec<u8> {
    all.resize(all.len().next_multiple_of(4), 0);
    all.extend(next);
    all
}

fn block(name: &str, value: &[u8], length: usize, text: u16, children: &[u8]) -> Vec<u8> {
    let mut all: Vec<u8> = [0, length as u16, text].iter().flat_map(|n: &u16| n.to_le_bytes()).collect();
    all.extend(name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    all = join(join(all, value), children);
    let size = (all.len() as u16).to_le_bytes();
    all[..2].copy_from_slice(&size);
    all
}
