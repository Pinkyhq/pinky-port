#![forbid(unsafe_code)]
mod common;
use common::*;
use place_reader::{Limits, types::*};
use project_writer::{MAX_SUPPLIED_BYTES, Options, Supply, prepare};

#[test]
fn every_address_and_kind_and_script_candidates() {
    let mut t = tree();
    let i = object(&mut t, 0, "Part", "part");
    for (name, address) in [
        ("Texture", "rbxassetid://001"),
        ("TextureId", "https://example.invalid/?id=2"),
        ("Image", "http://example.invalid/asset/3"),
        ("ShirtTemplate", "https://example.invalid/asset/?id=4&x=y"),
        ("PantsTemplate", "rbxassetid://5"),
        ("Graphic", "rbxassetid://6"),
        ("SkyboxBk", "rbxassetid://7"),
        ("SkyboxDn", "rbxassetid://8"),
        ("SkyboxFt", "rbxassetid://9"),
        ("SkyboxLf", "rbxassetid://10"),
        ("SkyboxRt", "rbxassetid://11"),
        ("SkyboxUp", "rbxassetid://12"),
        ("MeshId", "rbxassetid://13"),
        ("SoundId", "rbxassetid://14"),
        ("AnimationId", "rbxassetid://15"),
        ("Other", "rbxassetid://16"),
        ("Builtin", "rbxasset://textures/grid.png"),
        ("NotAnAddress", "hello ?id=999"),
        ("Query", "https://example.invalid/asset/?x=y&id=17#fragment"),
        (
            "Thumbnail",
            "http://example.invalid/Thumbs/Asset.ashx?Width=110&Height=110&AssetID=19",
        ),
        ("NotAThumbnail", "http://example.invalid/page?AssetID=20"),
    ] {
        t.instances[i]
            .properties
            .insert(name.into(), Value::String(address.into()));
    }
    t.instances[i].properties.insert(
        "Content".into(),
        Value::Content(Content::Uri("custom://resource".into())),
    );
    t.instances[i].properties.insert(
        "BinaryAsset".into(),
        Value::BinaryString(b"rbxassetid://18".to_vec()),
    );
    t.instances[i]
        .properties
        .insert("Blank".into(), Value::ContentId(String::new()));
    script(
        &mut t,
        0,
        "Script",
        "s",
        "local id = 123456\nrequire(42)\nlocal url = 'rbxassetid://987654'\n-- 777777\n",
    );
    let options = Options::default();
    let p = prepare(&t, &options, &Limits::default()).unwrap();
    for id in 1..=12 {
        assert!(
            p.assets_tsv.contains(&format!("\n{id}\timage\t")),
            "{}",
            p.assets_tsv
        );
    }
    for (id, kind) in [
        (13, "mesh"),
        (14, "sound"),
        (15, "animation"),
        (16, "other"),
        (17, "other"),
        (18, "other"),
        (19, "other"),
        (123456, "script"),
        (42, "script"),
        (987654, "script"),
    ] {
        assert!(p.assets_tsv.contains(&format!("\n{id}\t{kind}\t")));
    }
    assert!(!p.assets_tsv.contains("\n20\t"));
    assert!(
        p.assets_tsv
            .contains("custom://resource\tother\t\t/part\tneeds-file")
    );
    assert!(
        p.assets_tsv
            .contains("rbxasset://textures/grid.png\tother\t\t/part\tbuiltin")
    );
    assert!(!p.assets_tsv.contains("777777"));
    assert!(!p.assets_tsv.contains("999"));
}
#[test]
fn deduplicated_locations_are_capped_and_reports_are_escaped() {
    let mut t = tree();
    for n in 0..25 {
        let i = object(&mut t, 0, "Part", &format!("object{n}"));
        t.instances[i]
            .properties
            .insert("Texture".into(), Value::ContentId("rbxassetid://1".into()));
    }
    let options = Options::default();
    let p = prepare(&t, &options, &Limits::default()).unwrap();
    assert_eq!(p.assets_tsv.lines().count(), 2);
    assert!(p.assets_tsv.contains("/object19; ..."));
    assert!(!p.assets_tsv.contains("/object20"));
    t.instances[1].name = "x\t\n\u{202e}".into();
    t.instances[1].properties.remove("Texture");
    t.instances[1].properties.insert(
        "Texture".into(),
        Value::ContentId("odd:\t\n\u{202e}".into()),
    );
    let p = prepare(&t, &options, &Limits::default()).unwrap();
    assert!(!p.report.contains('\u{202e}'));
    assert!(!p.assets_tsv.contains('\u{202e}'));
    assert!(p.report.contains("\\u{202e}"));
}
fn asset_tree() -> place_reader::Tree {
    let mut t = tree();
    let i = object(&mut t, 0, "Part", "part");
    t.instances[i]
        .properties
        .insert("Texture".into(), Value::ContentId("rbxassetid://1".into()));
    t
}
#[test]
fn supplies_copy_all_allowed_extensions_and_choices_are_recorded() {
    let temp = Temp::default();
    let t = asset_tree();
    for (n, ext) in [
        "png", "jpg", "jpeg", "bmp", "tga", "mesh", "obj", "ogg", "mp3", "wav", "anim", "PNG",
    ]
    .iter()
    .enumerate()
    {
        let file = temp.0.join(format!("input.{ext}"));
        std::fs::write(&file, b"\0opaque supplied data\xff").unwrap();
        let options = Options {
            supplies: vec![Supply {
                id: "01".into(),
                file,
            }],
            confirm_rights: true,
            ..Options::default()
        };
        let p = prepare(&t, &options, &Limits::default()).unwrap();
        let out = temp.0.join(format!("out{n}"));
        p.write(&out).unwrap();
        assert_eq!(
            std::fs::read(out.join(format!("assets/1.{}", ext.to_ascii_lowercase()))).unwrap(),
            b"\0opaque supplied data\xff"
        );
        assert!(
            p.report
                .contains("The creator confirmed they own the content or have the rights to it.")
        );
        assert!(p.assets_tsv.contains("\tsupplied\n"));
    }
    for options in [
        Options {
            skips: vec!["1".into()],
            ..Options::default()
        },
        Options {
            skip_all: true,
            ..Options::default()
        },
    ] {
        let p = prepare(&t, &options, &Limits::default()).unwrap();
        assert!(p.assets_tsv.contains("\tskipped\n"));
        assert!(p.report.contains("1: skipped"));
    }
}
#[test]
fn supply_extensions_links_and_size_limits_are_refused_before_output() {
    let temp = Temp::default();
    let t = asset_tree();
    for ext in ["exe", "lua", "", "svg", "png.exe"] {
        let options = Options {
            supplies: vec![Supply {
                id: "1".into(),
                file: temp.0.join(format!("a.{ext}")),
            }],
            ..Options::default()
        };
        assert!(prepare(&t, &options, &Limits::default()).is_err());
    }
    let large = temp.0.join("large.png");
    std::fs::File::create(&large)
        .unwrap()
        .set_len(MAX_SUPPLIED_BYTES + 1)
        .unwrap();
    let options = Options {
        supplies: vec![Supply {
            id: "1".into(),
            file: large,
        }],
        confirm_rights: true,
        ..Options::default()
    };
    assert!(
        prepare(&t, &options, &Limits::default())
            .unwrap()
            .write(&temp.0.join("large-out"))
            .is_err()
    );
    assert!(!temp.0.join("large-out").exists());
    #[cfg(unix)]
    {
        let file = temp.0.join("input.png");
        std::fs::write(&file, b"asset").unwrap();
        let link = temp.0.join("link.png");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        let options = Options {
            supplies: vec![Supply {
                id: "1".into(),
                file: link,
            }],
            confirm_rights: true,
            ..Options::default()
        };
        assert!(
            prepare(&t, &options, &Limits::default())
                .unwrap()
                .write(&temp.0.join("link-out"))
                .is_err()
        );
        assert!(!temp.0.join("link-out").exists());
        let dirlink = temp.0.join("dirlink");
        std::os::unix::fs::symlink(&temp.0, &dirlink).unwrap();
        let options = Options {
            supplies: vec![Supply {
                id: "1".into(),
                file: dirlink.join("input.png"),
            }],
            confirm_rights: true,
            ..Options::default()
        };
        // A link above a supplied file is part of the creator's own folder layout; the file itself is regular.
        assert!(
            prepare(&t, &options, &Limits::default())
                .unwrap()
                .write(&temp.0.join("parent-link-out"))
                .is_ok()
        );
    }
}
#[test]
fn ambiguous_or_unknown_choices_are_refused() {
    let t = asset_tree();
    for options in [
        Options {
            skips: vec!["2".into()],
            ..Options::default()
        },
        Options {
            supplies: vec![Supply {
                id: "2".into(),
                file: "file.png".into(),
            }],
            ..Options::default()
        },
        Options {
            supplies: vec![Supply {
                id: "1".into(),
                file: "file.png".into(),
            }],
            skips: vec!["1".into()],
            ..Options::default()
        },
    ] {
        assert!(prepare(&t, &options, &Limits::default()).is_err());
    }
}

#[test]
fn names_are_string_properties_and_asset_ids_are_deduplicated() {
    let mut t = tree();
    let id = object(&mut t, 0, "Part", "rbxassetid://55");
    t.instances[id].properties.insert(
        "Other".into(),
        Value::String("https://example.invalid/asset/55".into()),
    );
    t.instances[id].properties.insert(
        "Decal Texture".into(),
        Value::String("rbxassetid://56".into()),
    );
    let options = Options::default();
    let p = prepare(&t, &options, &Limits::default()).unwrap();
    assert!(p.assets_tsv.contains("\n55\tother\t"));
    assert!(p.assets_tsv.contains("\n56\timage\t"));
    t.instances[id].properties.remove("Other");
    let p = prepare(&t, &options, &Limits::default()).unwrap();
    assert!(p.assets_tsv.contains("\n55\tother\t"));
}

#[test]
fn explicit_script_addresses_include_short_ids() {
    let mut t = tree();
    script(
        &mut t,
        0,
        "ModuleScript",
        "s",
        "local image = 'rbxassetid://42'\nlocal sound = [=[https://example.invalid/asset/43]=]\n",
    );
    let options = Options::default();
    let p = prepare(&t, &options, &Limits::default()).unwrap();
    assert!(p.assets_tsv.contains("\n42\tscript\t"));
    assert!(p.assets_tsv.contains("\n43\tscript\t"));
}

#[test]
fn image_properties_share_one_image_row() {
    for (class, name) in [
        ("ScrollingFrame", "TopImage"),
        ("ScrollingFrame", "MidImage"),
        ("ScrollingFrame", "BottomImage"),
        ("Sky", "MoonTextureId"),
        ("Sky", "SunTextureId"),
        ("ClickDetector", "CursorIcon"),
        ("Mouse", "Icon"),
        ("Pants", "Outfit1"),
        ("Shirt", "Outfit2"),
    ] {
        let mut t = tree();
        for (class, name) in [(class, name), ("ImageLabel", "Image")] {
            let id = object(&mut t, 0, class, class);
            t.instances[id]
                .properties
                .insert(name.into(), Value::Content(Content::Uri("123456".into())));
        }
        let options = Options::default();
        let p = prepare(&t, &options, &Limits::default()).unwrap();
        assert_eq!(p.assets_tsv.lines().count(), 2);
        assert!(
            p.assets_tsv.contains("\n123456\timage\t"),
            "{name} {}",
            p.assets_tsv
        );
    }
}
