#![forbid(unsafe_code)]
mod common;
use common::*;
use place_reader::{Limits, types::*};
use project_writer::{Options, prepare};

#[test]
fn reader_fixtures_match_xml_goldens() {
    for (fixture, golden) in [
        (
            include_bytes!("../../place_reader/tests/fixtures/all-values.rbxl").as_slice(),
            include_bytes!("goldens/binary.xml").as_slice(),
        ),
        (
            include_bytes!("../../place_reader/tests/fixtures/all-values-lz4.rbxl").as_slice(),
            include_bytes!("goldens/binary.xml").as_slice(),
        ),
        (
            include_bytes!("../../place_reader/tests/fixtures/all-values-zstd.rbxl").as_slice(),
            include_bytes!("goldens/binary.xml").as_slice(),
        ),
        (
            include_bytes!("../../place_reader/tests/fixtures/all-values.rbxlx").as_slice(),
            include_bytes!("goldens/xml.xml").as_slice(),
        ),
    ] {
        let tree = place_reader::read(fixture, &Limits::default()).unwrap();
        let options = Options::default();
        let project = prepare(&tree, &options, &Limits::default()).unwrap();
        assert_eq!(project.place_xml, golden);
    }
}
#[test]
fn script_fixture_matches_goldens_byte_for_byte() {
    let tree =
        place_reader::read(include_bytes!("fixtures/scripts.rbxlx"), &Limits::default()).unwrap();
    let options = Options::default();
    let project = prepare(&tree, &options, &Limits::default()).unwrap();
    assert_eq!(project.place_xml, include_bytes!("goldens/scripts.xml"));
    assert_eq!(project.scripts.len(), 4);
    for (s, (path, bytes)) in project.scripts.iter().zip([
        (
            "scripts/World/Logic/Start.server.lua",
            include_bytes!("goldens/Start.server.lua").as_slice(),
        ),
        (
            "scripts/World/Logic/Start.client.lua",
            include_bytes!("goldens/Start.client.lua").as_slice(),
        ),
        (
            "scripts/World/Logic/Start.lua",
            include_bytes!("goldens/Start.lua").as_slice(),
        ),
        (
            "scripts/World/Logic/Start (2).lua",
            include_bytes!("goldens/Start (2).lua").as_slice(),
        ),
    ]) {
        assert_eq!(s.file, path);
        assert_eq!(s.source, bytes);
    }
    assert!(project.write(&Temp::default().0.join("output")).is_err());
}
#[test]
fn every_additional_value_has_a_defined_form() {
    let mut t = tree();
    let id = object(&mut t, 0, "FutureClass", "All");
    let attributes = place_reader::types::read_attributes(
        include_bytes!("../../place_reader/tests/fixtures/attributes.bin"),
        &Limits::default(),
    )
    .unwrap();
    let p = &mut t.instances[id].properties;
    p.insert("AttributesSerialize".into(), Value::Attributes(attributes));
    p.insert(
        "Tags".into(),
        Value::Tags(vec!["hello".into(), "world".into()]),
    );
    p.insert(
        "MaterialColors".into(),
        Value::MaterialColors([[1, 2, 3]; 21]),
    );
    p.insert(
        "EnumItem".into(),
        Value::EnumItem {
            ty: "Material".into(),
            value: 256,
        },
    );
    p.insert("Object".into(), Value::Content(Content::Object(id)));
    p.insert("Shared".into(), Value::SharedString(vec![0, 255, 128]));
    p.insert("Net".into(), Value::NetAssetRef(vec![1, 2, 3]));
    p.insert("PropertiesSerialize".into(), Value::Attributes(Vec::new()));
    p.insert("NegativeZero".into(), Value::Float64(-0.0));
    p.insert("Tiny".into(), Value::Float32(f32::from_bits(1)));
    p.insert(
        "UnknownNewProperty".into(),
        Value::String("a<&\"\r\n\t b".into()),
    );
    let options = Options::default();
    let p = prepare(&t, &options, &Limits::default()).unwrap();
    let xml = std::str::from_utf8(&p.place_xml).unwrap();
    assert!(xml.contains(
        "<EnumItem name=\"EnumItem\"><Type>Material</Type><Value>256</Value></EnumItem>"
    ));
    assert!(xml.contains("<Content name=\"Object\"><object>R1</object></Content>"));
    assert!(xml.contains("<BinaryString name=\"Shared\">AP+A</BinaryString>"));
    assert!(xml.contains("<BinaryString name=\"Net\">AQID</BinaryString>"));
    assert!(xml.contains("<BinaryString name=\"PropertiesSerialize\">AAAAAA==</BinaryString>"));
    assert!(xml.contains("<double name=\"NegativeZero\">-0</double>"));
    assert!(xml.contains("a&lt;&amp;&quot;&#13;&#10;&#9; b"));
    for name in ["AttributesSerialize", "Tags", "MaterialColors"] {
        let start = format!("<BinaryString name=\"{name}\">");
        let encoded = xml.split_once(&start).unwrap().1.split('<').next().unwrap();
        let raw = place_reader::base64::decode(encoded.as_bytes(), &Limits::default()).unwrap();
        match name {
            "AttributesSerialize" => assert_eq!(
                place_reader::types::read_attributes(&raw, &Limits::default()).unwrap(),
                place_reader::types::read_attributes(
                    include_bytes!("../../place_reader/tests/fixtures/attributes.bin"),
                    &Limits::default()
                )
                .unwrap()
            ),
            "Tags" => assert_eq!(
                place_reader::types::read_tags(&raw, &Limits::default()).unwrap(),
                ["hello", "world"]
            ),
            _ => assert_eq!(
                place_reader::types::read_material_colors(&raw).unwrap(),
                [[1, 2, 3]; 21]
            ),
        }
    }
}
#[test]
fn naming_sanitizes_components_and_preserves_extensions() {
    let mut t = tree();
    let parent = object(&mut t, 0, "Folder", "../absolute\\root:");
    let names = [
        "x<x>x:x\"x/x\\x|x?x*",
        "control\t\r\n\u{7f}",
        "tail. ",
        "CON",
        "nul.txt",
        "COM1",
        "lPt9",
        "COM¹",
        "",
        ".",
        "..",
        "same",
        "SAME",
        "same",
    ];
    for name in names {
        script(&mut t, parent, "Script", name, "");
    }
    script(&mut t, parent, "ModuleScript", &"é".repeat(80), "");
    let options = Options::default();
    let p = prepare(&t, &options, &Limits::default()).unwrap();
    let files: Vec<_> = p.scripts.iter().map(|s| s.file.as_str()).collect();
    assert_eq!(
        files[0],
        "scripts/.._absolute_root_/x_x_x_x_x_x_x_x_x_.server.lua"
    );
    assert!(files[1].ends_with("control____.server.lua"));
    assert!(files[2].ends_with("tail__.server.lua"));
    for file in &files {
        assert!(!file.split('/').any(|c| c == ".."
            || c == "."
            || c.contains(['\\', ':', '<', '>', '"', '|', '?', '*'])));
    }
    assert!(files[11].ends_with("same.server.lua"));
    assert!(files[12].ends_with("SAME (2).server.lua"));
    assert!(files[13].ends_with("same (3).server.lua"));
    assert_eq!(files[14].rsplit('/').next().unwrap().len(), 104);
}
#[test]
fn preorder_referents_and_unknown_properties_are_preserved() {
    let mut t = tree();
    let a = object(&mut t, 0, "A", "A");
    let b = object(&mut t, 0, "B", "B");
    let c = object(&mut t, a, "C", "C");
    t.instances[b]
        .properties
        .insert("Future".into(), Value::Ref(Some(c)));
    let options = Options::default();
    let p = prepare(&t, &options, &Limits::default()).unwrap();
    let s = std::str::from_utf8(&p.place_xml).unwrap();
    assert!(s.contains("class=\"C\" referent=\"R2\""));
    assert!(s.contains("<Ref name=\"Future\">R2</Ref>"));
    assert!(!s.contains("External"));
    assert!(!s.contains("Meta"));
    assert!(!s.contains("SharedStrings"));
}
#[test]
fn malformed_trees_and_small_budgets_fail_without_writing() {
    let mut t = tree();
    let i = object(&mut t, 0, "Folder", "x");
    let options = Options::default();
    let limits = Limits {
        max_total_decoded_bytes: 1,
        ..Limits::default()
    };
    assert!(prepare(&t, &options, &limits).is_err());
    t.instances[i].children.push(i);
    assert!(prepare(&t, &options, &Limits::default()).is_err());
    t.instances[i].children.clear();
    t.instances[i].parent = Some(i);
    assert!(prepare(&t, &options, &Limits::default()).is_err());
    t.instances[i].parent = Some(0);
    t.instances[i]
        .properties
        .insert("bad".into(), Value::Ref(Some(999)));
    assert!(prepare(&t, &options, &Limits::default()).is_err());
}

#[test]
fn script_bytes_are_preserved_and_existing_empty_output_is_accepted() {
    let mut t = tree();
    let i = script(&mut t, 0, "Script", "binary", "");
    let bytes = b"\xff\0\r\nloadstring('x')\r\n";
    t.instances[i]
        .properties
        .insert("Source".into(), Value::BinaryString(bytes.to_vec()));
    let options = Options {
        confirm_rights: true,
        ..Options::default()
    };
    let p = prepare(&t, &options, &Limits::default()).unwrap();
    let temp = Temp::default();
    p.write(&temp.0).unwrap();
    assert_eq!(
        std::fs::read(temp.0.join("scripts/binary.server.lua")).unwrap(),
        bytes
    );
    assert!(p.report.contains("binary.server.lua:2: loadstring"));
}
#[test]
fn supplied_bytes_count_towards_the_total_output_limit() {
    let mut t = tree();
    let i = object(&mut t, 0, "Part", "p");
    t.instances[i]
        .properties
        .insert("Image".into(), Value::ContentId("rbxassetid://1".into()));
    let temp = Temp::default();
    let file = temp.0.join("a.png");
    std::fs::File::create(&file)
        .unwrap()
        .set_len(100_000)
        .unwrap();
    let options = Options {
        confirm_rights: true,
        supplies: vec![project_writer::Supply {
            id: "1".into(),
            file,
        }],
        ..Options::default()
    };
    let limits = Limits {
        max_total_decoded_bytes: 50_000,
        ..Limits::default()
    };
    let p = prepare(&t, &options, &limits).unwrap();
    let output = temp.0.join("out");
    assert!(p.write(&output).is_err());
    assert!(!output.exists());
}
