#![forbid(unsafe_code)]

use place_reader::{
    Limits, read,
    types::{Value, read_attributes},
};

fn blob(bytes: &[u8]) -> Vec<u8> {
    let mut out = (bytes.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(bytes);
    out
}

fn interleaved(values: &[i32]) -> Vec<u8> {
    let encoded: Vec<_> = values
        .iter()
        .map(|&v| ((v << 1) ^ (v >> 31)).to_be_bytes())
        .collect();
    (0..4)
        .flat_map(|i| encoded.iter().map(move |v| v[i]))
        .collect()
}

fn refs(values: &[i32]) -> Vec<u8> {
    interleaved(
        &values
            .iter()
            .enumerate()
            .map(|(i, &v)| v - if i == 0 { 0 } else { values[i - 1] })
            .collect::<Vec<_>>(),
    )
}

fn chunk(tag: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
    let mut result = tag.to_vec();
    result.extend(0u32.to_le_bytes());
    result.extend((bytes.len() as u32).to_le_bytes());
    result.extend(0u32.to_le_bytes());
    result.extend(bytes);
    result
}

fn header(classes: u32, instances: u32) -> Vec<u8> {
    let mut result = b"<roblox!\x89\xff\r\n\x1a\n\0\0".to_vec();
    result.extend(classes.to_le_bytes());
    result.extend(instances.to_le_bytes());
    result.extend([0; 8]);
    result
}

fn inst(ids: &[i32]) -> Vec<u8> {
    let mut out = 0u32.to_le_bytes().to_vec();
    out.extend(blob(b"Folder"));
    out.push(0);
    out.extend((ids.len() as u32).to_le_bytes());
    out.extend(refs(ids));
    chunk(b"INST", &out)
}

fn parent(children: &[i32], parents: &[i32]) -> Vec<u8> {
    let mut out = vec![0];
    out.extend((children.len() as u32).to_le_bytes());
    out.extend(refs(children));
    out.extend(refs(parents));
    chunk(b"PRNT", &out)
}

fn property(ty: u8, value: &[u8]) -> Vec<u8> {
    let mut out = 0u32.to_le_bytes().to_vec();
    out.extend(blob(b"Value"));
    out.push(ty);
    out.extend(value);
    chunk(b"PROP", &out)
}

fn file(extra: &[u8]) -> Vec<u8> {
    let mut out = header(1, 1);
    out.extend(inst(&[0]));
    out.extend(extra);
    out.extend(parent(&[0], &[-1]));
    out.extend(chunk(b"END\0", b"</roblox>"));
    out
}

fn error(bytes: &[u8]) -> &'static str {
    read(bytes, &Limits::default()).unwrap_err().0
}

#[test]
fn nonzero_chunk_reserved_word() {
    let mut bytes = file(&[]);
    bytes[44] = 1;
    assert_eq!(error(&bytes), "nonzero chunk reserved word");
}

#[test]
fn compressed_length_one_to_three() {
    for len in 1u32..=3 {
        let mut bytes = header(0, 0);
        bytes.extend(b"META");
        bytes.extend(len.to_le_bytes());
        bytes.extend(100u32.to_le_bytes());
        bytes.extend([0; 4]);
        bytes.extend(vec![0; len as usize]);
        assert!(read(&bytes, &Limits::default()).is_err());
    }
    let mut bytes = header(0, 0);
    bytes.extend(b"END\0");
    bytes.extend(1u32.to_le_bytes());
    bytes.extend([0; 8]);
    bytes.push(0);
    assert_eq!(error(&bytes), "compressed chunk shorter than four bytes");
}

#[test]
fn truncated_uncompressed_chunk() {
    let mut bytes = header(0, 0);
    bytes.extend(b"META");
    bytes.extend([0; 4]);
    bytes.extend(64u32.to_le_bytes());
    bytes.extend([0; 4]);
    bytes.push(0);
    assert_eq!(error(&bytes), "truncated input");
}

#[test]
fn referent_delta_overflow() {
    let mut data = 0u32.to_le_bytes().to_vec();
    data.extend(blob(b"Folder"));
    data.push(0);
    data.extend(2u32.to_le_bytes());
    data.extend(interleaved(&[i32::MAX, 1]));
    let mut bytes = header(1, 2);
    bytes.extend(chunk(b"INST", &data));
    assert_eq!(error(&bytes), "referent delta overflow");
}

#[test]
fn unknown_parent() {
    assert_eq!(error(&file(&parent(&[0], &[55]))), "unknown parent");
}

#[test]
fn child_listed_under_two_parents() {
    let mut bytes = header(1, 2);
    bytes.extend(inst(&[0, 1]));
    bytes.extend(parent(&[0, 0], &[1, -1]));
    assert_eq!(error(&bytes), "child listed under two parents");
}

#[test]
fn unknown_child() {
    assert_eq!(error(&file(&parent(&[5], &[-1]))), "unknown child");
}

#[test]
fn root_listed_twice() {
    assert_eq!(error(&file(&parent(&[0], &[-1]))), "root listed twice");
}

#[test]
fn parent_cycles_are_errors() {
    for (children, parents) in [(vec![0], vec![0]), (vec![0, 1], vec![1, 0])] {
        let mut bytes = header(1, children.len() as u32);
        bytes.extend(inst(&children));
        bytes.extend(parent(&children, &parents));
        bytes.extend(chunk(b"END\0", b""));
        assert_eq!(error(&bytes), "parent cycle");
    }
}

#[test]
fn content_truncated_before_external_count() {
    let mut data = interleaved(&[0]);
    data.extend([0; 8]);
    assert_eq!(error(&file(&property(34, &data))), "truncated input");
}

#[test]
fn content_uri_pool_underflow() {
    let mut data = interleaved(&[1]);
    data.extend([0; 12]);
    assert_eq!(
        error(&file(&property(34, &data))),
        "Content URI count mismatch"
    );
}

#[test]
fn content_object_pool_underflow() {
    let mut data = interleaved(&[2]);
    data.extend([0; 12]);
    assert_eq!(
        error(&file(&property(34, &data))),
        "Content object count mismatch"
    );
}

#[test]
fn chunk_length_memory_bomb() {
    for compressed in [0, 1, u32::MAX] {
        let mut bytes = header(0, 0);
        bytes.extend(b"META");
        bytes.extend(compressed.to_le_bytes());
        bytes.extend(u32::MAX.to_le_bytes());
        bytes.extend([0; 4]);
        assert_eq!(error(&bytes), "decoded chunk size limit exceeded");
    }
}

#[test]
fn file_header_count_memory_bombs() {
    assert_eq!(error(&header(u32::MAX, 0)), "class limit exceeded");
    assert_eq!(error(&header(0, u32::MAX)), "instance limit exceeded");
}

#[test]
fn file_header_counts_require_matching_chunks() {
    for (classes, instances) in [(1, 0), (0, 1000)] {
        let mut bytes = header(classes, instances);
        bytes.extend(chunk(b"END\0", b""));
        assert_eq!(error(&bytes), "binary header count mismatch");
    }
}

#[test]
fn compressed_length_memory_bomb() {
    let mut bytes = header(0, 0);
    bytes.extend(b"META");
    bytes.extend(u32::MAX.to_le_bytes());
    bytes.extend(4u32.to_le_bytes());
    bytes.extend([0; 4]);
    assert_eq!(error(&bytes), "truncated input");
}

#[test]
fn lz4_literals_do_not_match_partial_skippable_magic() {
    let mut bytes = header(0, 0);
    bytes.extend(b"SKIP");
    bytes.extend(5u32.to_le_bytes());
    bytes.extend(4u32.to_le_bytes());
    bytes.extend([0; 4]);
    bytes.extend([0x40, 0x2a, 0x4d, 0x18, 0]);
    bytes.extend(chunk(b"END\0", b""));
    assert!(read(&bytes, &Limits::default()).is_ok());
}

#[test]
fn metadata_count_memory_bomb() {
    assert_eq!(
        error(&file(&chunk(b"META", &u32::MAX.to_le_bytes()))),
        "count exceeds remaining bytes"
    );
}

#[test]
fn interleaved_inst_prnt_and_property_count_memory_bombs() {
    let mut data = 0u32.to_le_bytes().to_vec();
    data.extend(blob(b"Folder"));
    data.push(0);
    data.extend(1000u32.to_le_bytes());
    assert_eq!(
        error(&file(&chunk(
            b"INST",
            &[1u32.to_le_bytes().as_slice(), &data[4..]].concat()
        ))),
        "truncated input"
    );
    let data = [&[0], &u32::MAX.to_le_bytes()[..]].concat();
    assert_eq!(
        error(&file(&chunk(b"PRNT", &data))),
        "count exceeds remaining bytes"
    );
    assert_eq!(error(&file(&property(3, &[]))), "truncated input");
}

#[test]
fn string_length_memory_bomb() {
    assert_eq!(
        error(&file(&property(1, &u32::MAX.to_le_bytes()))),
        "string size limit exceeded"
    );
    assert_eq!(
        error(&file(&property(1, &1024u32.to_le_bytes()))),
        "truncated input"
    );
}

#[test]
fn number_sequence_keypoint_memory_bomb() {
    assert_eq!(
        error(&file(&property(21, &u32::MAX.to_le_bytes()))),
        "count exceeds remaining bytes"
    );
}

#[test]
fn color_sequence_keypoint_memory_bomb() {
    assert_eq!(
        error(&file(&property(22, &u32::MAX.to_le_bytes()))),
        "count exceeds remaining bytes"
    );
}

#[test]
fn content_uri_and_external_count_memory_bombs() {
    let mut data = interleaved(&[0]);
    data.extend(u32::MAX.to_le_bytes());
    assert_eq!(
        error(&file(&property(34, &data))),
        "count exceeds remaining bytes"
    );
    let mut data = interleaved(&[0]);
    data.extend([0; 8]);
    data.extend(u32::MAX.to_le_bytes());
    assert_eq!(error(&file(&property(34, &data))), "truncated input");
}

#[test]
fn shared_string_count_and_index_memory_bombs() {
    let data = [&[0; 4], &u32::MAX.to_le_bytes()[..]].concat();
    assert_eq!(
        error(&file(&chunk(b"SSTR", &data))),
        "count exceeds remaining bytes"
    );
    assert!(read(&file(&property(28, &[255; 4])), &Limits::default()).is_err());
}

fn attribute_bomb(ty: u8) -> Vec<u8> {
    let mut bytes = 1u32.to_le_bytes().to_vec();
    bytes.extend(blob(b"x"));
    bytes.push(ty);
    bytes.extend(u32::MAX.to_le_bytes());
    bytes
}

#[test]
fn attributes_number_sequence_keypoint_memory_bomb() {
    assert_eq!(
        read_attributes(&attribute_bomb(23), &Limits::default())
            .unwrap_err()
            .0,
        "count exceeds remaining bytes"
    );
}

#[test]
fn attributes_color_sequence_keypoint_memory_bomb() {
    assert_eq!(
        read_attributes(&attribute_bomb(25), &Limits::default())
            .unwrap_err()
            .0,
        "count exceeds remaining bytes"
    );
}

#[test]
fn attributes_string_length_memory_bomb() {
    assert_eq!(
        read_attributes(&attribute_bomb(2), &Limits::default())
            .unwrap_err()
            .0,
        "string size limit exceeded"
    );
}

#[test]
fn unique_id_multibyte_boundary() {
    let xml = format!(
        "<roblox version='4'><Item class='Folder'><Properties><UniqueId name='Id'>{}</UniqueId></Properties></Item></roblox>",
        "é".repeat(16)
    );
    assert_eq!(error(xml.as_bytes()), "invalid UniqueId");
}

#[test]
fn duplicate_unique_id_is_kept_without_clock_or_randomness() {
    let tree = read(
        include_bytes!("fixtures/all-values.rbxl"),
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(
        tree.instances[1].properties["v31"],
        tree.instances[2].properties["v31"]
    );
}

#[test]
fn shared_strings_have_no_poisonable_global_cache() {
    let bytes = include_bytes!("fixtures/all-values.rbxl");
    let mut tree = read(bytes, &Limits::default()).unwrap();
    if let Value::SharedString(data) = tree.instances[1].properties.get_mut("v28").unwrap() {
        data.clear();
    }
    assert_eq!(
        tree.instances[2].properties["v28"],
        Value::SharedString(b"shared\0data".to_vec())
    );
    assert_eq!(
        read(bytes, &Limits::default()).unwrap().instances[1].properties["v28"],
        Value::SharedString(b"shared\0data".to_vec())
    );
}

#[test]
fn xml_item_recursion_stack_overflow() {
    let xml = format!(
        "<roblox version='4'>{}{}</roblox>",
        "<Item class='Folder'>".repeat(100_000),
        "</Item>".repeat(100_000)
    );
    assert_eq!(error(xml.as_bytes()), "nesting depth limit exceeded");
}

#[test]
fn binary_parent_chain_stack_overflow() {
    let ids: Vec<i32> = (0..100_000).collect();
    let parents: Vec<i32> = (-1..99_999).collect();
    let mut bytes = header(1, 100_000);
    bytes.extend(inst(&ids));
    bytes.extend(parent(&ids, &parents));
    bytes.extend(chunk(b"END\0", b""));
    assert_eq!(error(&bytes), "nesting depth limit exceeded");
}

#[test]
fn xml_dtd_entity_expansion_and_invalid_references() {
    for text in [
        "<!DOCTYPE roblox><roblox version='4'/>",
        "<!DOCTYPE roblox [<!ENTITY x 'x'>]><roblox version='4'/>",
    ] {
        assert_eq!(
            error(text.as_bytes()),
            "DOCTYPE and markup declarations are forbidden"
        );
    }
    for text in [
        "&unknown;",
        "&#0;",
        "&#xD800;",
        "&#x110000;",
        "&#999999999999;",
        "&#-1;",
        "&amp",
        "&#x;",
    ] {
        let xml = format!("<roblox version='4'><Meta name='x'>{text}</Meta></roblox>");
        assert!(read(xml.as_bytes(), &Limits::default()).is_err(), "{text}");
    }
}

#[test]
fn xml_malformed_structure() {
    for xml in [
        "",
        "<roblox version='4'>",
        "<roblox version='4'></wrong>",
        "<roblox version='4'/><roblox version='4'/>",
        "<roblox version='4' version='4'/>",
        "<roblox version=4/>",
        "<roblox version='4'><!-- a--b --></roblox>",
        "<roblox version='4'><![CDATA[x]]></roblox>",
        "<roblox version='4'><?xml version='1.0'?></roblox>",
        "<roblox version='4'><Item class='X' referent='x'/><Item class='X' referent='x'/></roblox>",
    ] {
        assert!(read(xml.as_bytes(), &Limits::default()).is_err(), "{xml}");
    }
}

#[test]
fn xml_processing_instruction_and_declaration_syntax() {
    for xml in [
        "<?pi!data?><roblox version='4'/>",
        "<?xml extra='x' version='1.0'?><roblox version='4'/>",
        "<?xml version='1.0' standalone='maybe'?><roblox version='4'/>",
        "<?xml version='1.&#48;'?><roblox version='4'/>",
    ] {
        assert!(read(xml.as_bytes(), &Limits::default()).is_err(), "{xml}");
    }
}

#[test]
fn independent_limit_messages() {
    let binary = include_bytes!("fixtures/all-values.rbxl");
    for (limits, message) in [
        (
            Limits {
                max_file_bytes: 1,
                ..Limits::default()
            },
            "file size limit exceeded",
        ),
        (
            Limits {
                max_chunk_bytes: 1,
                ..Limits::default()
            },
            "decoded chunk size limit exceeded",
        ),
        (
            Limits {
                max_total_decoded_bytes: 2000,
                ..Limits::default()
            },
            "allocation budget exceeded",
        ),
        (
            Limits {
                max_instances: 1,
                ..Limits::default()
            },
            "instance limit exceeded",
        ),
        (
            Limits {
                max_classes: 0,
                ..Limits::default()
            },
            "class limit exceeded",
        ),
        (
            Limits {
                max_depth: 0,
                ..Limits::default()
            },
            "nesting depth limit exceeded",
        ),
        (
            Limits {
                max_string_bytes: 1,
                ..Limits::default()
            },
            "string size limit exceeded",
        ),
    ] {
        assert_eq!(read(binary, &limits).unwrap_err().0, message);
    }
    // The allocation budget includes the synthetic root; use enough budget for it.
    let mut bytes = header(0, 0);
    bytes.extend(chunk(b"SKIP", &[0; 1000]));
    bytes.extend(chunk(b"SKIP", &[0; 1000]));
    bytes.extend(chunk(b"END\0", b""));
    assert_eq!(
        read(
            &bytes,
            &Limits {
                max_total_decoded_bytes: 1500,
                ..Limits::default()
            }
        )
        .unwrap_err()
        .0,
        "total decoded size limit exceeded"
    );
}

#[test]
fn compact_frames_and_signed_pairs() {
    for (marker, rotation, expected) in [
        (2, vec![], [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]),
        (
            0,
            vec![1f32, 2., 3., 4.],
            [[-25., -20., 22.], [28., -19., 4.], [-10., 20., -9.]],
        ),
    ] {
        let mut data = vec![marker];
        for component in rotation {
            data.extend(component.to_le_bytes());
        }
        for n in [12f32, 3., 4.] {
            data.extend(n.to_bits().rotate_left(1).to_be_bytes());
        }
        let tree = read(&file(&property(17, &data)), &Limits::default()).unwrap();
        assert_eq!(
            tree.instances[1].properties.get("Value"),
            Some(&Value::CFrame(place_reader::types::CFrame {
                position: [12., 3., 4.],
                orientation: expected,
            }))
        );
    }
    let tree = read(
        &file(&property(15, &[0, 128, 255, 127])),
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(
        tree.instances[1].properties["Value"],
        Value::Vector2int16([-32768, 32767])
    );
    assert!(read(&file(&property(17, &[0; 28])), &Limits::default()).is_err());
}
