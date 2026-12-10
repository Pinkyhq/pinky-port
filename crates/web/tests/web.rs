#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::unreachable,
    clippy::arithmetic_side_effects
)]

use pinky_port_web::handle;
use place_reader::{Error, Limits};
use project_writer::{Options, Project, Supply};

const XML: &[u8] = include_bytes!("../../place_reader/tests/fixtures/all-values.rbxlx");
const BINARY: &[u8] = include_bytes!("../../place_reader/tests/fixtures/all-values.rbxl");
const GALLERY: &[u8] = include_bytes!("fixtures/gallery.rbxlx");
const SCRIPTS: &[u8] = include_bytes!("../../project_writer/tests/fixtures/scripts.rbxlx");
const SIGN: &[u8] = include_bytes!("fixtures/sign.rbxmx");
const TORCH: &[u8] = include_bytes!("fixtures/torch.rbxmx");

const GALLERY_ASSETS: &str = "id\tkind\tfile\twhere\tstatus\n\
    123\timage\t\t/Workspace/Wall/Decal; /Workspace/Floor/Decal\tneeds-file\n\
    456\tsound\t\t/Workspace/Floor/Sound\tneeds-file\n\
    789\timage\t\t/StarterGui/ScreenGui/ImageLabel\tneeds-file\n";
const GALLERY_SUPPLY_AND_SKIP: &str = "id\tkind\tfile\twhere\tstatus\n\
    123\timage\tassets/123.png\t/Workspace/Wall/Decal; /Workspace/Floor/Decal\tsupplied\n\
    456\tsound\t\t/Workspace/Floor/Sound\tskipped\n\
    789\timage\t\t/StarterGui/ScreenGui/ImageLabel\tneeds-file\n";
const GALLERY_SUPPLY_AND_SKIP_ALL: &str = "id\tkind\tfile\twhere\tstatus\n\
    123\timage\tassets/123.png\t/Workspace/Wall/Decal; /Workspace/Floor/Decal\tsupplied\n\
    456\tsound\t\t/Workspace/Floor/Sound\tskipped\n\
    789\timage\t\t/StarterGui/ScreenGui/ImageLabel\tskipped\n";

fn number(packet: &mut Vec<u8>, value: usize) -> Result<(), Error> {
    let value = u32::try_from(value).map_err(|_| Error("test packet is too large"))?;
    packet.extend_from_slice(&value.to_le_bytes());
    Ok(())
}

fn entry(packet: &mut Vec<u8>, bytes: &[u8]) -> Result<(), Error> {
    number(packet, bytes.len())?;
    packet.extend_from_slice(bytes);
    Ok(())
}

fn scan(file: &[u8]) -> Result<Vec<u8>, Error> {
    let mut request = vec![1];
    entry(&mut request, file)?;
    Ok(request)
}

fn build(file: &[u8], options: &[&[u8]]) -> Result<Vec<u8>, Error> {
    let mut request = vec![2];
    entry(&mut request, file)?;
    number(&mut request, options.len())?;
    for option in options {
        request.extend_from_slice(option);
    }
    Ok(request)
}

fn supply(id: &[u8], name: &[u8]) -> Result<Vec<u8>, Error> {
    let mut option = vec![2];
    entry(&mut option, id)?;
    entry(&mut option, name)?;
    Ok(option)
}

fn scan_response(report: &str, assets: &str) -> Result<Vec<u8>, Error> {
    let mut response = vec![0];
    entry(&mut response, report.as_bytes())?;
    entry(&mut response, assets.as_bytes())?;
    Ok(response)
}

fn build_response<'a>(
    project: &Project<'_>,
    assets: &str,
    scripts: impl ExactSizeIterator<Item = (&'a str, &'a [u8])>,
) -> Result<Vec<u8>, Error> {
    let mut response = scan_response(&project.report, assets)?;
    entry(&mut response, &project.place_xml)?;
    number(&mut response, scripts.len())?;
    for (path, source) in scripts {
        entry(&mut response, path.as_bytes())?;
        entry(&mut response, source)?;
    }
    Ok(response)
}

fn assert_error(request: &[u8], message: &str) -> Result<(), Error> {
    let mut expected = vec![1];
    entry(&mut expected, message.as_bytes())?;
    assert_eq!(handle(request), expected, "expected error: {message}");
    Ok(())
}

#[test]
fn scans_match_the_writer() -> Result<(), Error> {
    let limits = Limits::default();
    let options = Options::default();
    for (name, fixture) in [("XML", XML), ("binary", BINARY), ("gallery", GALLERY)] {
        let tree = place_reader::read(fixture, &limits)?;
        let project = project_writer::prepare(&tree, &options, &limits)?;
        let assets = if name == "gallery" {
            assert_eq!(project.assets_tsv, GALLERY_ASSETS);
            GALLERY_ASSETS
        } else {
            &project.assets_tsv
        };
        assert_eq!(
            handle(&scan(fixture)?),
            scan_response(&project.report, assets)?,
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn builds_match_the_writer_including_script_order() -> Result<(), Error> {
    let limits = Limits::default();
    let options = Options {
        confirm_rights: true,
        ..Options::default()
    };
    for (name, fixture) in [
        ("XML", XML),
        ("binary", BINARY),
        ("gallery", GALLERY),
        ("scripts", SCRIPTS),
    ] {
        let tree = place_reader::read(fixture, &limits)?;
        let project = project_writer::prepare(&tree, &options, &limits)?;
        let scripts = project
            .scripts
            .iter()
            .map(|script| (script.file.as_str(), script.source));
        assert_eq!(
            handle(&build(fixture, &[&[4]])?),
            build_response(&project, &project.assets_tsv, scripts)?,
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn gallery_builds_record_supplies_and_skips() -> Result<(), Error> {
    let limits = Limits::default();
    let tree = place_reader::read(GALLERY, &limits)?;
    let file = supply(b"123", b"123.png")?;
    let skip = b"\x01\x03\0\0\x00456";
    for (skip_all, choice, manifest) in [
        (false, skip.as_slice(), GALLERY_SUPPLY_AND_SKIP),
        (true, &[3], GALLERY_SUPPLY_AND_SKIP_ALL),
    ] {
        let options = Options {
            supplies: vec![Supply {
                id: "123".into(),
                file: "123.png".into(),
            }],
            skips: if skip_all {
                Vec::new()
            } else {
                vec!["456".into()]
            },
            skip_all,
            confirm_rights: true,
        };
        let project = project_writer::prepare(&tree, &options, &limits)?;
        assert_eq!(project.assets_tsv, manifest);
        let expected_scripts = [(
            "scripts/ServerScriptService/Main.server.lua",
            b"print(\"gallery\")".as_slice(),
        )];
        assert_eq!(
            handle(&build(GALLERY, &[&file, choice, &[4]])?),
            build_response(&project, manifest, expected_scripts.into_iter())?,
        );
    }
    Ok(())
}

#[test]
fn model_builds_keep_their_roots_at_the_top() -> Result<(), Error> {
    let limits = Limits::default();
    let manifest = "id\tkind\tfile\twhere\tstatus\n\
        123\timage\tassets/123.png\t/Sign/Board/Face\tsupplied\n\
        456\tsound\t\t/Sign/Board/Chime\tskipped\n";
    let options = Options {
        supplies: vec![Supply {
            id: "123".into(),
            file: "123.png".into(),
        }],
        skips: Vec::new(),
        skip_all: true,
        confirm_rights: true,
    };
    let sign = place_reader::read(SIGN, &limits)?;
    let project = project_writer::prepare(&sign, &options, &limits)?;
    assert_eq!(project.assets_tsv, manifest);
    let place = String::from_utf8_lossy(&project.place_xml);
    assert!(place.contains("<pinky version=\"1\" era=\"e1\">\n<Item class=\"Model\""));
    let expected_scripts = [(
        "scripts/Sign/Board/Greeter.server.lua",
        b"print(\"sign\")".as_slice(),
    )];
    assert_eq!(
        handle(&build(SIGN, &[&supply(b"123", b"123.png")?, &[3], &[4]])?),
        build_response(&project, manifest, expected_scripts.into_iter())?,
    );
    let torch = place_reader::read(TORCH, &limits)?;
    let confirmed = Options {
        confirm_rights: true,
        ..Options::default()
    };
    let torch = project_writer::prepare(&torch, &confirmed, &limits)?;
    assert!(
        String::from_utf8_lossy(&torch.place_xml)
            .contains("<pinky version=\"1\" era=\"e1\">\n<Item class=\"Tool\"")
    );
    assert_eq!(torch.assets_tsv, "id\tkind\tfile\twhere\tstatus\n");
    Ok(())
}

#[test]
fn file_kinds_are_the_three_suffix_lists() {
    assert_eq!(
        handle(&[3]),
        b"\0\x0c\0\0\0.rbxl .rbxlx\x0c\0\0\0.rbxm .rbxmx\x0f\0\0\0.rbxs .lua .txt"
    );
}

#[test]
fn file_kinds_rejects_trailing_bytes() -> Result<(), Error> {
    assert_error(&[3, 0], "trailing bytes in request")
}

#[test]
fn build_requires_rights_confirmation() -> Result<(), Error> {
    assert_error(&build(GALLERY, &[])?, "rights confirmation required")
}

#[test]
fn unknown_commands_and_options_are_refused() -> Result<(), Error> {
    assert_error(&[255], "unknown command")?;
    assert_error(&build(GALLERY, &[&[4], &[255]])?, "unknown option kind")
}

#[test]
fn truncated_fields_and_trailing_bytes_are_refused() -> Result<(), Error> {
    for request in [b"".as_slice(), b"\x01\x01\0\0", b"\x01\x02\0\0\0a"] {
        assert_error(request, "truncated request")?;
    }
    assert_error(&build(GALLERY, &[b"\x01\x02\0\0\0a"])?, "truncated request")?;
    for mut request in [scan(GALLERY)?, build(GALLERY, &[&[4]])?] {
        request.push(0);
        assert_error(&request, "trailing bytes in request")?;
    }
    Ok(())
}

#[test]
fn option_count_is_bounded() -> Result<(), Error> {
    let options = vec![b"\x04".as_slice(); 100_000];
    let expected = handle(&build(GALLERY, &[&[4]])?);
    assert_eq!(handle(&build(GALLERY, &options)?), expected);
    let mut request = vec![2];
    entry(&mut request, GALLERY)?;
    number(&mut request, 100_001)?;
    assert_error(&request, "too many options")
}

#[test]
fn option_text_must_be_utf8() -> Result<(), Error> {
    for option in [b"\x01\x01\0\0\0\xff".to_vec(), supply(b"123", b"\xff.png")?] {
        assert_error(
            &build(GALLERY, &[&[4], &option])?,
            "option must be valid UTF-8",
        )?;
    }
    Ok(())
}

#[test]
fn supplies_require_file_names() -> Result<(), Error> {
    for name in ["assets/123.png", "assets\\123.png", "", ".", ".."] {
        let file = supply(b"123", name.as_bytes())?;
        assert_error(
            &build(GALLERY, &[&[4], &file])?,
            "supplied file must be a file name",
        )?;
    }
    Ok(())
}

#[test]
fn invalid_asset_choices_return_the_writer_errors() -> Result<(), Error> {
    let disallowed = supply(b"123", b"asset.gif")?;
    assert_error(
        &build(GALLERY, &[&[4], &disallowed])?,
        "supplied file extension is not allowed",
    )?;
    let file = supply(b"123", b"123.png")?;
    assert_error(
        &build(GALLERY, &[&[4], &file, &file])?,
        "duplicate or conflicting asset choice",
    )?;
    let unknown = supply(b"1", b"1.png")?;
    assert_error(
        &build(GALLERY, &[&[4], &unknown])?,
        "supply ID was not found in asset properties",
    )
}

#[test]
fn corrupt_place_returns_the_reader_error() -> Result<(), Error> {
    assert_error(&scan(b"<place/>")?, "invalid XML root or version")
}
