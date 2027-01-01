//! Language detection needs every header, but only the selected dictionary.
use std::{env, fs, path::PathBuf};

#[path = "../shapes/src/deflate.rs"]
mod deflate;
#[path = "../shapes/src/pack.rs"]
mod pack;

fn compress(raw: &[u8]) -> Vec<u8> {
    let packed = deflate::deflate(raw);
    assert_eq!(pack::inflate(&packed).as_deref(), Some(raw));
    packed
}

fn main() {
    println!("cargo:rerun-if-changed=src/lang");
    println!("cargo:rerun-if-changed=src/emoji");
    println!("cargo:rerun-if-changed=../shapes/src/deflate.rs");
    println!("cargo:rerun-if-changed=../shapes/src/pack.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut keys = None;
    for file in fs::read_dir("src/lang").unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "txt") {
            continue;
        }
        let name = path.file_stem().unwrap().to_str().unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let header: usize = text.split_inclusive('\n').take_while(|line| line.starts_with('@')).map(str::len).sum();
        let (head, body) = text.split_at(header);
        fs::write(out.join(format!("{name}.head")), head).unwrap();
        // The English keys are identical across translations. Sort by key
        // so translators can reorder lines without changing the mapping.
        let mut entries: Vec<_> = body.lines().map(|line| line.split_once(" = ").expect("invalid translation")).collect();
        entries.sort_unstable_by_key(|&(key, _)| key);
        let (names, values): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
        if name != "en" {
            let names = names.join("\n");
            if let Some(expected) = &keys {
                assert_eq!(expected, &names, "translation keys differ in {name}");
            } else {
                keys = Some(names);
            }
        } else {
            assert!(names.is_empty());
        }
        fs::write(out.join(format!("{name}.deflate")), compress(values.join("\n").as_bytes())).unwrap();
    }
    fs::write(out.join("keys.deflate"), compress(keys.unwrap().as_bytes())).unwrap();
    for dir in ["src/emoji", "src/emoji/names"] {
        for file in fs::read_dir(dir).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "txt") {
                let name = path.file_stem().unwrap().to_str().unwrap();
                fs::write(out.join(format!("emoji-{name}.deflate")), compress(&fs::read(&path).unwrap())).unwrap();
            }
        }
    }
}
