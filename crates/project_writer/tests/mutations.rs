#![forbid(unsafe_code)]
mod common;
use common::*;
use place_reader::{Limits, types::Value};
use project_writer::{Options, prepare};
fn contained(root: &std::path::Path, path: &std::path::Path) {
    for entry in std::fs::read_dir(path).unwrap() {
        let path = entry.unwrap().path();
        assert!(
            !std::fs::symlink_metadata(&path)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(path.canonicalize().unwrap().starts_with(root));
        if path.is_dir() {
            contained(root, &path);
        }
    }
}
#[test]
fn twenty_thousand_mutated_fixture_trees_never_escape_or_panic() {
    let temp = Temp::default();
    let sentinel = temp.0.join("outside-sentinel");
    std::fs::write(&sentinel, b"unchanged").unwrap();
    let output = temp.0.join("output");
    let options = Options {
        confirm_rights: true,
        ..Options::default()
    };
    let mut state = 0x37ab_9001u64;
    let mut succeeded = 0;
    for n in 0..20_000 {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let mut t =
            place_reader::read(include_bytes!("fixtures/scripts.rbxlx"), &Limits::default())
                .unwrap();
        let id = 1 + (state as usize % 6);
        let name = match n % 10 {
            0 => "..".to_owned(),
            1 => "/outside-sentinel".into(),
            2 => "C:\\outside-sentinel".into(),
            3 => "CON".into(),
            4 => "nul.txt".into(),
            5 => "a/../../outside-sentinel".into(),
            6 => "é".repeat(60),
            7 => "x\n\t\u{202e}".into(),
            8 => "same".into(),
            _ => format!("x{state}"),
        };
        t.instances[id].name = name;
        match n % 9 {
            0 => t.instances[id]
                .properties
                .insert("Future".into(), Value::Float64(f64::from_bits(state))),
            1 => t.instances[id]
                .properties
                .insert("Future".into(), Value::Ref(Some(state as usize))),
            2 => {
                t.instances[id].children.push(id);
                None
            }
            3 => {
                t.instances[id].parent = Some(state as usize);
                None
            }
            4 => t.instances[id].properties.insert(
                "Bytes".into(),
                Value::BinaryString(state.to_le_bytes().to_vec()),
            ),
            5 => t.instances[id]
                .properties
                .insert("Future".into(), Value::String("<>&\"\r\n".into())),
            6 => {
                t.instances[0].children.push(id);
                None
            }
            _ => None,
        };
        let result = std::panic::catch_unwind(|| {
            if let Ok(p) = prepare(&t, &options, &Limits::default()) {
                p.write(&output).unwrap();
                true
            } else {
                false
            }
        });
        assert!(result.is_ok(), "mutation {n}");
        if result.unwrap() {
            succeeded += 1;
            contained(&output.canonicalize().unwrap(), &output);
            std::fs::remove_dir_all(&output).unwrap();
        }
        assert_eq!(std::fs::read(&sentinel).unwrap(), b"unchanged");
        assert_eq!(std::fs::read_dir(&temp.0).unwrap().count(), 1);
    }
    assert!(succeeded > 10_000);
    // Exercise the direct-construction API alongside fixture mutations.
    let mut t = tree();
    let p = object(&mut t, 0, "Folder", "..");
    script(&mut t, p, "Script", "/absolute", "");
    prepare(&t, &options, &Limits::default())
        .unwrap()
        .write(&output)
        .unwrap();
    contained(&output.canonicalize().unwrap(), &output);
}
