use place_reader::{Limits, read};
use project_writer::{Options, prepare};

// A binary file stores every text value the same way; plain text is written readably, other bytes as base64.
#[test]
fn byte_strings_are_readable_when_they_are_plain_text() {
    let xml = br#"<roblox version="4"><Item class="Lighting" referent="a"><Properties>
<BinaryString name="TimeOfDay">MTQ6MDA6MDA=</BinaryString>
<BinaryString name="Tags">YQBi</BinaryString>
</Properties></Item></roblox>"#;
    let tree = read(xml, &Limits::default()).unwrap();
    let options = Options {
        confirm_rights: true,
        ..Options::default()
    };
    let project = prepare(&tree, &options, &Limits::default()).unwrap();
    let text = String::from_utf8(project.place_xml.clone()).unwrap();
    assert!(
        text.contains(r#"<string name="TimeOfDay">14:00:00</string>"#),
        "{text}"
    );
    assert!(
        text.contains(r#"<BinaryString name="Tags">YQBi</BinaryString>"#),
        "{text}"
    );
}
