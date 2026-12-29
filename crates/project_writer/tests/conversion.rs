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
#[test]
fn a_font_face_also_gets_the_font_item_it_stands_for() {
    let face = |family: &str, weight: u16, style: &str| {
        format!(
            "<Font name='FontFace'><Family><url>rbxasset://fonts/families/{family}.json</url></Family><Weight>{weight}</Weight><Style>{style}</Style></Font>"
        )
    };
    let mut xml = String::from("<roblox version='4'>");
    for (name, props) in [
        ("Cartoon", face("ComicNeueAngular", 400, "Normal")),
        ("Bold", face("SourceSansPro", 700, "Normal")),
        ("Light", face("SourceSansPro", 300, "Normal")),
        ("Italic", face("SourceSansPro", 400, "Italic")),
        ("ArialBold", face("Arial", 700, "Normal")),
        ("Legacy", face("LegacyArial", 400, "Normal")),
        (
            "Kept",
            format!(
                "<token name='Font'>3</token>{}",
                face("ComicNeueAngular", 400, "Normal")
            ),
        ),
        ("Newer", face("GothamSSm", 500, "Normal")),
        ("Semibold", face("SourceSansPro", 600, "Normal")),
        ("BoldCartoon", face("ComicNeueAngular", 700, "Normal")),
    ] {
        xml += &format!(
            "<Item class='TextLabel'><Properties><string name='Name'>{name}</string>{props}</Properties></Item>"
        );
    }
    xml += "</roblox>";
    let tree = place_reader::read(xml.as_bytes(), &Limits::default()).unwrap();
    let options = Options::default();
    let project = prepare(&tree, &options, &Limits::default()).unwrap();
    let out = std::str::from_utf8(&project.place_xml).unwrap();
    let font = |name: &str| {
        let marker = format!("<string name=\"Name\">{name}</string>");
        let item = out.split(marker.as_str()).nth(1).unwrap();
        let item = item.split("</Properties>").next().unwrap();
        assert!(
            item.contains("<Font name=\"FontFace\">"),
            "{name} keeps its FontFace"
        );
        let tokens: Vec<_> = item.match_indices("<token name=\"Font\">").collect();
        assert!(tokens.len() <= 1, "{name}");
        item.split("<token name=\"Font\">")
            .nth(1)
            .map(|rest| rest.split('<').next().unwrap().to_owned())
    };
    for (name, item) in [
        ("Cartoon", Some("9")),
        ("Bold", Some("4")),
        ("Light", Some("5")),
        ("Italic", Some("6")),
        ("ArialBold", Some("2")),
        ("Legacy", Some("0")),
        ("Kept", Some("3")),
        ("Newer", None),
        ("Semibold", None),
        ("BoldCartoon", None),
    ] {
        assert_eq!(font(name).as_deref(), item, "{name}");
    }
}

#[test]
fn named_and_empty_tokens_reach_project() {
    let xml = br#"<roblox version="4"><Item class="Part"><Properties>
        <token name="Material">Plastic</token><token name="Shape"/>
        <token name="Other">A&amp;B</token>
    </Properties></Item></roblox>"#;
    let limits = Limits::default();
    let tree = place_reader::read(xml, &limits).unwrap();
    let options = Options::default();
    let project = prepare(&tree, &options, &limits).unwrap();
    let text = std::str::from_utf8(&project.place_xml).unwrap();
    assert!(text.contains(r#"<token name="Material">Plastic</token>"#));
    assert!(text.contains(r#"<token name="Shape"></token>"#));
    assert!(text.contains(r#"<token name="Other">A&amp;B</token>"#));
}

#[test]
fn color_sequence_envelopes_reach_project() {
    let xml = br#"<roblox version="4"><Item class="ParticleEmitter"><Properties>
        <ColorSequence name="Color">0 1 0 0 0.25 1 0 1 0 0.5 </ColorSequence>
    </Properties></Item></roblox>"#;
    let binary = include_bytes!("../../place_reader/tests/fixtures/all-values.rbxl");
    let limits = Limits::default();
    for (input, expected) in [
        (xml.as_slice(), "0 1 0 0 0.25 1 0 1 0 0.5 "),
        (binary.as_slice(), "0 1 0 0 7 1 0 1 0 8 "),
    ] {
        let tree = place_reader::read(input, &limits).unwrap();
        let options = Options::default();
        let project = prepare(&tree, &options, &limits).unwrap();
        let text = std::str::from_utf8(&project.place_xml).unwrap();
        let (_, sequence) = text.split_once("<ColorSequence ").unwrap();
        assert_eq!(
            sequence
                .split_once('>')
                .unwrap()
                .1
                .split_once('<')
                .unwrap()
                .0,
            expected
        );
    }
}

#[test]
fn embedded_content_is_empty_and_reported() {
    for child in ["<binary>AQID</binary>", "<hash>abc</hash>"] {
        let xml = format!(
            "<roblox version='4'><Item class='Decal'><Properties><Content name='Texture'>{child}</Content><string name='Name'>Mark</string></Properties></Item><Item class='Part'/></roblox>"
        );
        let limits = Limits::default();
        let tree = place_reader::read(xml.as_bytes(), &limits).unwrap();
        assert_eq!(tree.instances.len(), 3);
        let options = Options::default();
        let project = prepare(&tree, &options, &limits).unwrap();
        assert!(
            std::str::from_utf8(&project.place_xml)
                .unwrap()
                .contains(r#"<Content name="Texture"><null></null></Content>"#)
        );
        assert!(
            project
                .report
                .contains("Unresolved embedded content at /Mark.Texture")
        );
        assert_eq!(project.assets_tsv.lines().count(), 1);
    }
    let limits = Limits {
        max_string_bytes: 12,
        ..Limits::default()
    };
    let xml = b"<roblox version='4'><Item class='Decal'><Properties><Content name='Texture'><binary>AAAAAAAAAAAAAAAA</binary></Content></Properties></Item></roblox>";
    assert_eq!(
        place_reader::read(xml, &limits).unwrap_err().0,
        "string size limit exceeded"
    );
}
