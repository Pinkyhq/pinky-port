#![forbid(unsafe_code)]

use place_reader::{Limits, read, types::*};

#[test]
fn binary_every_chunk_and_value_type() {
    let fixtures = [
        include_bytes!("fixtures/all-values.rbxl").as_slice(),
        include_bytes!("fixtures/all-values-lz4.rbxl"),
        include_bytes!("fixtures/all-values-zstd.rbxl"),
    ];
    let first = read(fixtures[0], &Limits::default()).unwrap();
    for bytes in fixtures {
        assert_eq!(read(bytes, &Limits::default()).unwrap(), first);
    }
    assert_eq!(first.instances.len(), 4);
    assert_eq!(first.instances[0].children, [1, 3]);
    assert_eq!(first.instances[1].children, [2]);
    assert_eq!(first.instances[2].parent, Some(1));
    assert_eq!(first.instances[1].name, "First");
    assert_eq!(first.instances[2].name, "Child");
    assert_eq!(first.instances[3].name, "Last");
    assert_eq!(first.metadata["Creator"], "fixture");
    let p = &first.instances[1].properties;
    assert_eq!(p.len(), 31);
    assert!(!p.contains_key("Unknown"));
    assert!(!p.contains_key("NoType"));
    let expected = [
        ("v1", Value::BinaryString(vec![b'r', b'a', b'w', 255, 0])),
        ("v2", Value::Bool(false)),
        ("v3", Value::Int32(-123)),
        ("v4", Value::Float32(1.25)),
        ("v5", Value::Float64(1.5)),
        (
            "v6",
            Value::UDim(UDim {
                scale: 0.5,
                offset: -1,
            }),
        ),
        (
            "v7",
            Value::UDim2([
                UDim {
                    scale: 1.0,
                    offset: 7,
                },
                UDim {
                    scale: 4.0,
                    offset: 10,
                },
            ]),
        ),
        (
            "v8",
            Value::Ray {
                origin: [1.0, 2.0, 3.0],
                direction: [4.0, 5.0, 6.0],
            },
        ),
        ("v9", Value::Faces(1)),
        ("v10", Value::Axes(1)),
        ("v11", Value::BrickColor(1)),
        ("v12", Value::Color3([1.0, 0.0, 0.0])),
        ("v13", Value::Vector2([1.0, 4.0])),
        ("v14", Value::Vector3([1.0, 4.0, 7.0])),
        (
            "v16",
            Value::CFrame(CFrame {
                position: [1.0, 4.0, 7.0],
                orientation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            }),
        ),
        ("v18", Value::Enum(0)),
        ("v19", Value::Ref(Some(2))),
        ("v20", Value::Vector3int16([-1, 2, 3])),
        (
            "v21",
            Value::NumberSequence(vec![
                NumberKeypoint {
                    time: 0.0,
                    value: 1.0,
                    envelope: 0.25,
                },
                NumberKeypoint {
                    time: 1.0,
                    value: 2.0,
                    envelope: 0.5,
                },
            ]),
        ),
        (
            "v22",
            Value::ColorSequence(vec![
                ColorKeypoint {
                    envelope: 7.0,
                    time: 0.0,
                    color: [1.0, 0.0, 0.0],
                },
                ColorKeypoint {
                    envelope: 8.0,
                    time: 1.0,
                    color: [0.0, 1.0, 0.0],
                },
            ]),
        ),
        ("v23", Value::NumberRange([1.0, 2.0])),
        ("v24", Value::Rect([[1.0, 4.0], [7.0, 10.0]])),
        ("v25", Value::PhysicalProperties(None)),
        ("v26", Value::Color3uint8([1, 4, 7])),
        ("v27", Value::Int64(-1)),
        ("v28", Value::SharedString(b"shared\0data".to_vec())),
        ("v30", Value::OptionalCFrame(None)),
        (
            "v31",
            Value::UniqueId(UniqueId {
                index: 7,
                time: 8,
                random: 9,
            }),
        ),
        (
            "v32",
            Value::Font(Font {
                family: "family".into(),
                weight: 700,
                style: 1,
                cached_face_id: Some("cached".into()),
            }),
        ),
        ("v33", Value::SecurityCapabilities(1)),
        ("v34", Value::Content(Content::Uri("asset://one".into()))),
    ];
    for (key, value) in expected {
        assert_eq!(p[key], value, "{key}");
    }
    let q = &first.instances[2].properties;
    assert_eq!(q["v27"], Value::Int64(i64::MIN));
    assert_eq!(q["v33"], Value::SecurityCapabilities(u64::MAX));
    assert_eq!(q["v34"], Value::Content(Content::Object(1)));
    assert_eq!(
        q["v25"],
        Value::PhysicalProperties(Some([1.0, 2.0, 3.0, 4.0, 5.0, 1.0]))
    );
    assert_eq!(
        q["v32"],
        Value::Font(Font {
            family: "family".into(),
            weight: 400,
            style: 0,
            cached_face_id: None
        })
    );
    assert_eq!(
        q["v16"],
        Value::CFrame(CFrame {
            position: [2.0, 5.0, 8.0],
            orientation: [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]]
        })
    );
    let r = &first.instances[3].properties;
    assert_eq!(
        r["v16"],
        Value::CFrame(CFrame {
            position: [3.0, 6.0, 9.0],
            orientation: [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]]
        })
    );
    assert_eq!(r["v27"], Value::Int64(i64::MAX));
    assert_eq!(
        r["v25"],
        Value::PhysicalProperties(Some([6.0, 7.0, 8.0, 9.0, 10.0, 11.0]))
    );
}

#[test]
fn xml_every_typed_value_and_later_rewrites() {
    let tree = read(
        include_bytes!("fixtures/all-values.rbxlx"),
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(tree.instances.len(), 4);
    assert_eq!(tree.instances[0].children, [1, 3]);
    assert_eq!(tree.instances[1].children, [2]);
    assert_eq!(tree.instances[2].name, "Child");
    assert_eq!(tree.metadata["Creator"], "fixture");
    let p = &tree.instances[1].properties;
    let frame = CFrame {
        position: [1.0, 2.0, 3.0],
        orientation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    };
    let expected = [
        ("Text", Value::String("a&<>\"'A🙂<raw>&".into())),
        ("Source", Value::String("return 1 < 2".into())),
        ("Bytes", Value::BinaryString(vec![0, 255, 128])),
        ("Bool", Value::Bool(true)),
        ("Int", Value::Int32(-123)),
        ("Int64", Value::Int64(i64::MIN)),
        ("Float", Value::Float32(1.25)),
        ("Double", Value::Float64(-2.75)),
        ("Infinity", Value::Float32(f32::INFINITY)),
        ("Enum", Value::Enum(u32::MAX)),
        ("Capabilities", Value::SecurityCapabilities(u64::MAX)),
        (
            "Id",
            Value::UniqueId(UniqueId {
                index: 7,
                time: 8,
                random: 9,
            }),
        ),
        ("Axes", Value::Axes(7)),
        ("Faces", Value::Faces(63)),
        ("Vector2", Value::Vector2([1.0, 2.0])),
        ("Vector3", Value::Vector3([1.0, 2.0, 3.0])),
        ("Vector2int16", Value::Vector2int16([-1, 2])),
        ("Vector3int16", Value::Vector3int16([-1, 2, -3])),
        (
            "UDim",
            Value::UDim(UDim {
                scale: 0.5,
                offset: -7,
            }),
        ),
        (
            "UDim2",
            Value::UDim2([
                UDim {
                    scale: 0.5,
                    offset: -7,
                },
                UDim {
                    scale: 1.0,
                    offset: 8,
                },
            ]),
        ),
        ("Color", Value::Color3([0.5, 1.0, 0.0])),
        ("PackedColor", Value::Color3([1.0, 0.0, 0.0])),
        ("ColorBytes", Value::Color3uint8([1, 2, 3])),
        ("Frame", Value::CFrame(frame)),
        ("Optional", Value::OptionalCFrame(Some(frame))),
        ("Absent", Value::OptionalCFrame(None)),
        (
            "Ray",
            Value::Ray {
                origin: [1.0, 2.0, 3.0],
                direction: [4.0, 5.0, 6.0],
            },
        ),
        ("Rect", Value::Rect([[1.0, 2.0], [3.0, 4.0]])),
        ("Range", Value::NumberRange([-1.0, 2.0])),
        (
            "Numbers",
            Value::NumberSequence(vec![
                NumberKeypoint {
                    time: 0.0,
                    value: 1.0,
                    envelope: 0.25,
                },
                NumberKeypoint {
                    time: 1.0,
                    value: 2.0,
                    envelope: 0.5,
                },
            ]),
        ),
        (
            "Colors",
            Value::ColorSequence(vec![
                ColorKeypoint {
                    envelope: 0.0,
                    time: 0.0,
                    color: [1.0, 0.0, 0.0],
                },
                ColorKeypoint {
                    envelope: 0.0,
                    time: 1.0,
                    color: [0.0, 1.0, 0.0],
                },
            ]),
        ),
        (
            "Physics",
            Value::PhysicalProperties(Some([1.0, 2.0, 3.0, 4.0, 5.0, 6.0])),
        ),
        ("DefaultPhysics", Value::PhysicalProperties(None)),
        (
            "Content",
            Value::Content(Content::Uri("asset://one".into())),
        ),
        ("NoContent", Value::Content(Content::None)),
        ("ContentId", Value::ContentId("asset://two".into())),
        ("NoContentId", Value::ContentId(String::new())),
        (
            "Font",
            Value::Font(Font {
                family: "family".into(),
                weight: 700,
                style: 1,
                cached_face_id: Some("cached".into()),
            }),
        ),
        (
            "DefaultFont",
            Value::Font(Font {
                family: "rbxasset://fonts/families/SourceSansPro.json".into(),
                weight: 400,
                style: 0,
                cached_face_id: None,
            }),
        ),
        ("Later", Value::Ref(Some(3))),
        ("Null", Value::Ref(None)),
        ("Shared", Value::SharedString(b"shared\0data".to_vec())),
        ("NetAsset", Value::NetAssetRef(b"shared\0data".to_vec())),
    ];
    assert_eq!(p.len(), expected.len() + 1);
    for (key, value) in expected {
        assert_eq!(p[key], value, "{key}");
    }
    assert!(matches!(p["NaN"],Value::Float64(n) if n.is_nan()));
    assert!(!p.contains_key("Unknown"));
    assert_eq!(p["Id"], tree.instances[3].properties["Id"]);
}

#[test]
fn tags_material_colors_and_attributes_are_explicit_decoders() {
    assert_eq!(
        read_tags(b"one\0\0two\0", &Limits::default()).unwrap(),
        ["one", "two"]
    );
    assert!(read_tags(&[255], &Limits::default()).is_err());
    let mut bytes = vec![0; 6];
    bytes.extend(0..63);
    let colors = read_material_colors(&bytes).unwrap();
    assert_eq!(colors[0], [0, 1, 2]);
    assert_eq!(colors[20], [60, 61, 62]);
    assert!(read_material_colors(&bytes[..68]).is_err());
    let bytes = include_bytes!("fixtures/attributes.bin");
    let attrs = read_attributes(bytes, &Limits::default()).unwrap();
    assert_eq!(attrs.len(), 20);
    assert_eq!(
        attrs.iter().find(|(k, _)| k == "bool").unwrap().1,
        Value::Bool(true)
    );
    assert_eq!(
        attrs.iter().find(|(k, _)| k == "string").unwrap().1,
        Value::BinaryString(b"raw\xff".to_vec())
    );
    assert_eq!(
        attrs.iter().find(|(k, _)| k == "enum").unwrap().1,
        Value::EnumItem {
            ty: "Material".into(),
            value: 12
        }
    );
    assert_eq!(
        attrs.iter().find(|(k, _)| k == "font").unwrap().1,
        Value::Font(Font {
            family: "family".into(),
            weight: 700,
            style: 1,
            cached_face_id: Some("cached".into())
        })
    );
    for (key, value) in [
        ("int", Value::Int32(-42)),
        ("float", Value::Float32(1.25)),
        ("double", Value::Float64(2.75)),
        (
            "udim",
            Value::UDim(UDim {
                scale: 0.5,
                offset: -7,
            }),
        ),
        (
            "udim2",
            Value::UDim2([
                UDim {
                    scale: 0.5,
                    offset: -7,
                },
                UDim {
                    scale: 1.0,
                    offset: 8,
                },
            ]),
        ),
        ("brick", Value::BrickColor(194)),
        ("color", Value::Color3([1.0, 0.0, 0.5])),
        ("vector2", Value::Vector2([1.0, 2.0])),
        ("vector3", Value::Vector3([1.0, 2.0, 3.0])),
        (
            "frame",
            Value::CFrame(CFrame {
                position: [1.0, 2.0, 3.0],
                orientation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            }),
        ),
        (
            "fullframe",
            Value::CFrame(CFrame {
                position: [1.0, 2.0, 3.0],
                orientation: [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]],
            }),
        ),
        (
            "numbers",
            Value::NumberSequence(vec![
                NumberKeypoint {
                    time: 0.0,
                    value: 1.0,
                    envelope: 0.25,
                },
                NumberKeypoint {
                    time: 1.0,
                    value: 2.0,
                    envelope: 0.5,
                },
            ]),
        ),
        (
            "colors",
            Value::ColorSequence(vec![
                ColorKeypoint {
                    envelope: 0.0,
                    time: 0.0,
                    color: [1.0, 0.0, 0.0],
                },
                ColorKeypoint {
                    envelope: 0.0,
                    time: 1.0,
                    color: [0.0, 1.0, 0.0],
                },
            ]),
        ),
        ("range", Value::NumberRange([-1.0, 2.0])),
        ("rect", Value::Rect([[1.0, 2.0], [3.0, 4.0]])),
        ("empty", Value::BinaryString(Vec::new())),
    ] {
        assert_eq!(
            attrs.iter().find(|(k, _)| k == key).unwrap().1,
            value,
            "{key}"
        );
    }
}

#[test]
fn property_names_and_file_types_are_preserved_without_schema_conversion() {
    let xml=b"<roblox version='4'><Item class='TextLabel'><Properties><token name='Font'>3</token><int name='Value'>7</int><BinaryString name='AttributesSerialize'>/////w==</BinaryString><string name='size'>raw</string></Properties></Item></roblox>";
    let tree = read(xml, &Limits::default()).unwrap();
    let p = &tree.instances[1].properties;
    assert_eq!(p["Font"], Value::Enum(3));
    assert_eq!(p["Value"], Value::Int32(7));
    assert_eq!(p["AttributesSerialize"], Value::BinaryString(vec![255; 4]));
    assert_eq!(p["size"], Value::String("raw".into()));
    assert!(!p.contains_key("FontFace"));
    assert!(!p.contains_key("Size"));
}

#[test]
fn xml_whitespace_text_and_null_referents() {
    let bytes = b"<roblox version='4'><Item class='Folder' referent='null'><Properties><string name='Blank'> \r\n\t </string><string name='CData'><![CDATA[ \t ]]></string><Ref name='Null'>null</Ref></Properties></Item></roblox>";
    let tree = read(bytes, &Limits::default()).unwrap();
    let p = &tree.instances[1].properties;
    assert_eq!(p["Blank"], Value::String(String::new()));
    assert_eq!(p["CData"], Value::String(" \t ".into()));
    assert_eq!(p["Null"], Value::Ref(None));
}

#[test]
fn xml_unicode_names() {
    let xml = "<roblox version='4'><Item class='Folder'><Properties><A\u{301} name='Ignored'/><string name='Value'>ok</string></Properties></Item></roblox>";
    let tree = read(xml.as_bytes(), &Limits::default()).unwrap();
    assert_eq!(
        tree.instances[1].properties["Value"],
        Value::String("ok".into())
    );
}

#[test]
fn xml_utf16_byte_orders() {
    let xml = "<?xml version='1.0' encoding='UTF-16'?><roblox version='4'><Item class='Folder'><Properties><string name='Name'>A🙂</string></Properties></Item></roblox>";
    for little in [true, false] {
        let mut bytes = if little {
            vec![255, 254]
        } else {
            vec![254, 255]
        };
        for unit in xml.encode_utf16() {
            bytes.extend(if little {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            });
        }
        let tree = read(&bytes, &Limits::default()).unwrap();
        assert_eq!(tree.instances[1].name, "A🙂");
        bytes.pop();
        assert!(read(&bytes, &Limits::default()).is_err());
    }
}

#[test]
fn decimal_bytes_preserve_utf8_text() {
    let xml = r#"<roblox version="4"><Item class="Script"><Properties>
        <string name="Name">&#195;&#169;&#240;&#159;&#153;&#130;</string>
        <ProtectedString name="Source">return "&#195;&#169;é&#233;&#xE9;&#128578;<![CDATA[&#195;&#169;]]>"</ProtectedString>
        <string name="&#195;&#169;">&#226;&#130;&#172;</string>
    </Properties></Item></roblox>"#;
    let t = read(xml.as_bytes(), &Limits::default()).unwrap();
    let i = &t.instances[1];
    assert_eq!(i.name, "é🙂");
    assert_eq!(
        i.properties["Source"],
        Value::String(r#"return "éééé🙂&#195;&#169;""#.into())
    );
    assert_eq!(i.properties["é"], Value::String("€".into()));
}

#[test]
fn boolean_spellings_in_properties_and_physics() {
    for (word, expected) in [
        ("True", true),
        ("TRUE", true),
        ("true", true),
        ("False", false),
        ("FALSE", false),
        ("false", false),
    ] {
        let fields = if expected {
            "<Density>1</Density><Friction>0</Friction><Elasticity>0</Elasticity><FrictionWeight>1</FrictionWeight><ElasticityWeight>1</ElasticityWeight>"
        } else {
            ""
        };
        let xml = format!(
            "<roblox version='4'><Item class='Part'><Properties><bool name='Anchored'>{word}</bool><PhysicalProperties name='Physics'><CustomPhysics>{word}</CustomPhysics>{fields}</PhysicalProperties></Properties></Item></roblox>"
        );
        let t = read(xml.as_bytes(), &Limits::default()).unwrap();
        let p = &t.instances[1].properties;
        assert_eq!(p["Anchored"], Value::Bool(expected));
        assert_eq!(
            p["Physics"],
            Value::PhysicalProperties(expected.then_some([1., 0., 0., 1., 1., 1.]))
        );
    }
}

#[test]
fn nil_skips_typed_assignment_before_conversion() {
    let xml = br#"<roblox version="4" xmlns:xsi="urn:xsi"><Item class="Part"><Properties>
        <bool name="Anchored">true</bool><bool name="Anchored" xsi:nil="true">false</bool>
        <float name="Size" xsi:nil="TRUE"/><Vector3 name="Position" xsi:nil="True"/>
        <string name="Name" xsi:nil="true">Ignored</string>
        <int name="A" nil="true">1</int><int name="B" other:nil="true">2</int>
        <int name="C" xsi:nil="FALSE">3</int><int name="D" xsi:nil="1">4</int>
        <NumberRange name="Range" xsi:nil="true">2 3</NumberRange>
    </Properties></Item></roblox>"#;
    let tree = read(xml, &Limits::default()).unwrap();
    let i = &tree.instances[1];
    assert_eq!(i.name, "Part");
    assert_eq!(i.properties.len(), 6);
    assert_eq!(i.properties["Anchored"], Value::Bool(true));
    for (key, n) in [("A", 1), ("B", 2), ("C", 3), ("D", 4)] {
        assert_eq!(i.properties[key], Value::Int32(n));
    }
    assert_eq!(i.properties["Range"], Value::NumberRange([2., 3.]));
}

#[test]
fn missing_target_clears_earlier_binding() {
    let xml = br#"<roblox version="4"><Item class="ObjectValue"><Properties>
        <Ref name="Value">A</Ref><Ref name="Value">B</Ref>
        <Ref name="Other">B</Ref><Ref name="Other">A</Ref>
        <Ref name="Ignored">nil</Ref><Ref name="Empty"/><Ref name="Null">null</Ref>
        <Ref name="Queued">A</Ref><Ref name="Queued">null</Ref>
    </Properties></Item><Item class="Part" referent="A"/><Item class="Folder" referent=""/></roblox>"#;
    let tree = read(xml, &Limits::default()).unwrap();
    let p = &tree.instances[1].properties;
    assert_eq!(p["Value"], Value::Ref(None));
    assert_eq!(p["Other"], Value::Ref(Some(2)));
    assert!(!p.contains_key("Ignored"));
    assert_eq!(p["Empty"], Value::Ref(None));
    assert_eq!(p["Null"], Value::Ref(None));
    assert_eq!(p["Queued"], Value::Ref(Some(2)));
}

#[test]
fn spaces_between_text_fragments_survive() {
    let xml = br#"<roblox version="4"><Item class="Script"><Properties>
        <ProtectedString name="Source"><![CDATA[return]]> <![CDATA[123]]></ProtectedString>
        <string name="Name"> <!--a-->one<!--b-->&#9;<!--c-->two<!--d--> </string>
        <string name="Blank"> <!--e-->&#9;</string>
    </Properties></Item></roblox>"#;
    let tree = read(xml, &Limits::default()).unwrap();
    let i = &tree.instances[1];
    assert_eq!(i.properties["Source"], Value::String("return 123".into()));
    assert_eq!(i.name, " one\ttwo ");
    assert_eq!(i.properties["Blank"], Value::String(String::new()));
}
