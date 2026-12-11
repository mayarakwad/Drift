// The local windows-link (vendor/) declares Windows functions without naming their DLLs,
// so link import libraries for the system DLLs the app's libraries call: MinGW's own, then
// windows-targets' complete GNU import library (already on the search path through winit)
// for DLLs MinGW doesn't ship here (dwmapi, imm32, uxtheme, shlwapi...).
//
// It also gives drift.exe its file icon. This toolchain ships no windres, so the icon resource is
// written here as a small COFF object (no crates) and handed to the linker.
fn main() {
    let target = std::env::var("TARGET").unwrap_or_default();
    if target.contains("windows-gnu") {
        for lib in [
            "kernel32", "user32", "gdi32", "shell32", "ole32", "oleaut32", "advapi32", "ntdll", "userenv", "ws2_32",
            "comctl32", "opengl32", "bcrypt", "uuid", "windows.0.52.0",
        ] {
            println!("cargo:rustc-link-lib=dylib={lib}");
        }
    }
    println!("cargo:rerun-if-changed=assets/drift.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if target.contains("windows-gnu") && target.starts_with("x86_64") {
        if let Err(e) = embed_icon() {
            // The exe still works without it; say so instead of failing the build.
            println!("cargo:warning=could not embed assets/drift.ico: {e}");
        }
    }
}

fn u16le(b: &[u8], at: usize) -> usize {
    u16::from_le_bytes([b[at], b[at + 1]]) as usize
}
fn u32le(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
}
fn put16(v: &mut Vec<u8>, x: usize) {
    v.extend_from_slice(&(x as u16).to_le_bytes());
}
fn put32(v: &mut Vec<u8>, x: usize) {
    v.extend_from_slice(&(x as u32).to_le_bytes());
}

/// Reads assets/drift.ico and writes $OUT_DIR/drift-icon.o holding RT_ICON + RT_GROUP_ICON
/// resources, then asks the linker to include it in the binaries.
fn embed_icon() -> Result<(), String> {
    let ico = std::fs::read("assets/drift.ico").map_err(|e| e.to_string())?;
    if ico.len() < 6 || u16le(&ico, 0) != 0 || u16le(&ico, 2) != 1 {
        return Err("not an .ico file".into());
    }
    let n = u16le(&ico, 4);
    // (width, height, colours, planes, bits, image bytes)
    let mut imgs: Vec<([u8; 2], u8, usize, usize, Vec<u8>)> = Vec::new();
    for i in 0..n {
        let e = 6 + i * 16;
        let size = u32le(&ico, e + 8);
        let off = u32le(&ico, e + 12);
        let data = ico.get(off..off + size).ok_or("icon data out of range")?.to_vec();
        imgs.push(([ico[e], ico[e + 1]], ico[e + 2], u16le(&ico, e + 4), u16le(&ico, e + 6), data));
    }
    // Group directory (what RT_GROUP_ICON holds): like the .ico header, but ids instead of offsets.
    let mut group = Vec::new();
    put16(&mut group, 0);
    put16(&mut group, 1);
    put16(&mut group, n);
    for (i, (wh, colors, planes, bits, data)) in imgs.iter().enumerate() {
        group.extend_from_slice(&[wh[0], wh[1], *colors, 0]);
        put16(&mut group, *planes);
        put16(&mut group, *bits);
        put32(&mut group, data.len());
        put16(&mut group, i + 1);
    }

    // Resource tree: root -> type -> id -> language -> data entry.
    // Types sorted by id: RT_ICON (3), RT_GROUP_ICON (14).
    let dir = |entries: usize| 16 + entries * 8;
    let root = 0usize;
    let icon_type = root + dir(2);
    let group_type = icon_type + dir(n);
    let icon_langs = group_type + dir(1);
    let group_lang = icon_langs + n * dir(1);
    let entries0 = group_lang + dir(1);
    let data0 = entries0 + (n + 1) * 16;
    let mut data_at = Vec::new(); // (offset of each blob)
    let mut cur = data0;
    for blob in imgs.iter().map(|i| &i.4).chain(std::iter::once(&group)) {
        data_at.push(cur);
        cur += (blob.len() + 3) & !3;
    }
    let total = cur;

    let mut sec = Vec::with_capacity(total);
    let mut relocs: Vec<usize> = Vec::new();
    let head = |v: &mut Vec<u8>, ids: usize| {
        put32(v, 0); // characteristics
        put32(v, 0); // timestamp
        put16(v, 0); // version
        put16(v, 0);
        put16(v, 0); // named entries
        put16(v, ids);
    };
    const SUB: usize = 0x8000_0000;
    head(&mut sec, 2);
    put32(&mut sec, 3);
    put32(&mut sec, SUB | icon_type);
    put32(&mut sec, 14);
    put32(&mut sec, SUB | group_type);
    head(&mut sec, n);
    for i in 0..n {
        put32(&mut sec, i + 1);
        put32(&mut sec, SUB | (icon_langs + i * dir(1)));
    }
    head(&mut sec, 1);
    put32(&mut sec, 1);
    put32(&mut sec, SUB | group_lang);
    for i in 0..n {
        head(&mut sec, 1);
        put32(&mut sec, 0x409);
        put32(&mut sec, entries0 + i * 16);
    }
    head(&mut sec, 1);
    put32(&mut sec, 0x409);
    put32(&mut sec, entries0 + n * 16);
    for (i, blob) in imgs.iter().map(|i| &i.4).chain(std::iter::once(&group)).enumerate() {
        relocs.push(sec.len());
        put32(&mut sec, data_at[i]); // RVA of the data, fixed up by the linker
        put32(&mut sec, blob.len());
        put32(&mut sec, 0);
        put32(&mut sec, 0);
    }
    assert_eq!(sec.len(), data0);
    for blob in imgs.iter().map(|i| &i.4).chain(std::iter::once(&group)) {
        sec.extend_from_slice(blob);
        while sec.len() % 4 != 0 {
            sec.push(0);
        }
    }
    assert_eq!(sec.len(), total);

    // COFF object: file header, one section, its relocations, one symbol, empty string table.
    let raw_at = 20 + 40;
    let reloc_at = raw_at + sec.len();
    let sym_at = reloc_at + relocs.len() * 10;
    let mut o = Vec::new();
    put16(&mut o, 0x8664); // AMD64
    put16(&mut o, 1);
    put32(&mut o, 0);
    put32(&mut o, sym_at);
    put32(&mut o, 1);
    put16(&mut o, 0);
    put16(&mut o, 0);
    o.extend_from_slice(b".rsrc\0\0\0");
    put32(&mut o, 0);
    put32(&mut o, 0);
    put32(&mut o, sec.len());
    put32(&mut o, raw_at);
    put32(&mut o, reloc_at);
    put32(&mut o, 0);
    put16(&mut o, relocs.len());
    put16(&mut o, 0);
    put32(&mut o, 0xC030_0040);
    o.extend_from_slice(&sec);
    for r in &relocs {
        put32(&mut o, *r);
        put32(&mut o, 0); // symbol 0: the section itself
        put16(&mut o, 3); // IMAGE_REL_AMD64_ADDR32NB
    }
    o.extend_from_slice(b".rsrc\0\0\0");
    put32(&mut o, 0);
    put16(&mut o, 1);
    put16(&mut o, 0);
    o.push(3); // static
    o.push(0);
    put32(&mut o, 4); // string table size

    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").map_err(|e| e.to_string())?).join("drift-icon.o");
    std::fs::write(&out, &o).map_err(|e| e.to_string())?;
    println!("cargo:rustc-link-arg-bins={}", out.display());
    Ok(())
}
