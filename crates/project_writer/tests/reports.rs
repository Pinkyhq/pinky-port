#![forbid(unsafe_code)]
mod common;
use common::*;
use place_reader::Limits;
use project_writer::{Options, prepare};

fn report(source: &str) -> String {
    let mut t = tree();
    script(&mut t, 0, "Script", "code", source);
    let options = Options::default();
    prepare(&t, &options, &Limits::default()).unwrap().report
}
#[test]
fn tokenizer_finds_every_new_syntax_construct_with_lines() {
    for (code, expected) in [
        ("x += 1", "compound assignment"),
        ("x -= 1", "compound assignment"),
        ("x *= 1", "compound assignment"),
        ("x /= 1", "compound assignment"),
        ("x %= 1", "compound assignment"),
        ("x ^= 1", "compound assignment"),
        ("x ..= 'a'", "compound assignment"),
        ("while true do continue end", "continue statement"),
        ("local x: number = 1", "local type annotation"),
        ("local a, b: string = ''", "local type annotation"),
        ("function f(x: number) end", "parameter type annotation"),
        (
            "local f = function(x: string) end",
            "parameter type annotation",
        ),
        ("export type X = number", "type declaration"),
        ("type X = { value: number }", "type declaration"),
        ("type X<T> = T", "type declaration"),
        ("local a = `hello {name}`", "backtick string"),
        ("local a = if x then 1 else 2", "if expression"),
        ("return if x then 1 else 2", "if expression"),
    ] {
        let r = report(&format!("-- comment\n{code}\n"));
        assert!(
            r.contains(&format!("scripts/code.server.lua:2: {expected}")),
            "{code}: {r}"
        );
    }
}
#[test]
fn tokenizer_ignores_strings_comments_and_old_syntax_lookalikes() {
    let code = r####"local a = "x += 1 continue local x: number type X = if x then 1 else 2 `quote`"
local b = 'escaped \' += continue local x: number'
local c = [==[x += 1 continue type X = `quote`]==]
-- x += 1 continue local x: number function f(x: number) export type X = `hi`
--[=[x += 1
continue
local x: number
]=]
local continue = 1
local type = function(x) return x end
object:method()
function object:method(x) return x end
if x then a() else if y then b() end end
if x then a() elseif y then b() else c() end
f(
continue
)
"####;
    let r = report(code);
    let syntax = r
        .split_once("Scripts using newer syntax\n")
        .unwrap()
        .1
        .split_once("Scripts to review")
        .unwrap()
        .0;
    assert!(syntax.trim().is_empty(), "{syntax}");
}
#[test]
fn review_list_contains_every_requested_api_and_obfuscation_sign() {
    let mut source = String::from(
        "loadstring('code')\nrequire(123)\ngetfenv()\nsetfenv()\ngame:GetService('HttpService')\ngame:GetService('InsertService')\nTeleportService:Call()\nMarketplaceService:Call()\n",
    );
    source.push_str(&"string.char(65); ".repeat(21));
    source.push('\n');
    source.push_str("local s = '");
    source.push_str(&"\\065".repeat(21));
    source.push_str("'\n");
    source.push_str(&" ".repeat(2001));
    source.push('\n');
    let r = report(&source);
    for (line, reason) in [
        (1, "loadstring"),
        (2, "numeric require"),
        (3, "getfenv"),
        (4, "setfenv"),
        (5, "HttpService"),
        (6, "InsertService"),
        (7, "TeleportService"),
        (8, "MarketplaceService"),
        (9, "more than 20 string.char uses"),
        (10, "more than 20 backslash escapes"),
        (11, "line over 2,000 characters"),
    ] {
        assert!(
            r.contains(&format!("scripts/code.server.lua:{line}: {reason}")),
            "{r}"
        );
    }
    let r = report(
        "-- loadstring require(123) getfenv setfenv HttpService\nlocal x = 'loadstring getfenv require(123)'\nlocal y = [=[MarketplaceService documentation]=]\n",
    );
    let review = r
        .split_once("Scripts to review\n")
        .unwrap()
        .1
        .split_once("Creator confirmation")
        .unwrap()
        .0;
    assert!(review.trim().is_empty());
    let mut source = String::from("-- ");
    source.push_str(&"=".repeat(2001));
    source.push_str("\n--[[ ");
    source.push_str(&"\\".repeat(21));
    source.push_str(" ]]\nlocal z = 1 -- ");
    source.push_str(&"\\".repeat(21));
    source.push('\n');
    let r = report(&source);
    let review = r
        .split_once("Scripts to review\n")
        .unwrap()
        .1
        .split_once("Creator confirmation")
        .unwrap()
        .0;
    assert!(review.trim().is_empty(), "{review}");
}
#[test]
fn rigs_packages_confirmation_and_written_report() {
    let mut t = tree();
    let six = object(&mut t, 0, "Model", "Six");
    object(&mut t, six, "Humanoid", "Humanoid");
    for name in [
        "Head",
        "Torso",
        "Left Arm",
        "Right Arm",
        "Left Leg",
        "Right Leg",
    ] {
        object(&mut t, six, "Part", name);
    }
    let fifteen = object(&mut t, 0, "Model", "Fifteen");
    object(&mut t, fifteen, "Humanoid", "Humanoid");
    for name in [
        "Head",
        "UpperTorso",
        "LowerTorso",
        "LeftUpperArm",
        "LeftLowerArm",
        "LeftHand",
        "RightUpperArm",
        "RightLowerArm",
        "RightHand",
        "LeftUpperLeg",
        "LeftLowerLeg",
        "LeftFoot",
        "RightUpperLeg",
        "RightLowerLeg",
        "RightFoot",
    ] {
        object(&mut t, fifteen, "MeshPart", name);
    }
    let incomplete = object(&mut t, 0, "Model", "Incomplete");
    object(&mut t, incomplete, "Humanoid", "Humanoid");
    object(&mut t, incomplete, "Part", "Head");
    object(&mut t, 0, "PackageLink", "Package");
    let options = Options {
        confirm_rights: true,
        ..Options::default()
    };
    let p = prepare(&t, &options, &Limits::default()).unwrap();
    assert!(p.report.contains("six-part: /Six"));
    assert!(p.report.contains("fifteen-part: /Fifteen"));
    assert!(!p.report.contains("part: /Incomplete"));
    assert!(p.report.contains("Packages\n/Package"));
    let temp = Temp::default();
    let out = temp.0.join("out");
    p.write(&out).unwrap();
    assert_eq!(
        std::fs::read_to_string(out.join("report.txt")).unwrap(),
        p.report
    );
}

#[test]
fn skip_choices_for_builtin_content_are_recorded() {
    let mut t = tree();
    let i = object(&mut t, 0, "Part", "p");
    t.instances[i].properties.insert(
        "Texture".into(),
        place_reader::types::Value::ContentId("rbxasset://textures/grid.png".into()),
    );
    let options = Options {
        skips: vec!["rbxasset://textures/grid.png".into()],
        ..Options::default()
    };
    let p = prepare(&t, &options, &Limits::default()).unwrap();
    assert!(
        p.report
            .contains("Requested skip: rbxasset://textures/grid.png")
    );
    assert!(p.assets_tsv.contains("\tbuiltin\n"));
}

#[test]
fn review_handles_literal_api_names_and_long_service_strings() {
    let r = report("local f = _G['loadstring']\ngame:GetService([=[HttpService]=])\n");
    assert!(r.contains("code.server.lua:1: loadstring"));
    assert!(r.contains("code.server.lua:2: HttpService"));
}
fn movement_report(class: &str, source: &str) -> String {
    let mut t = tree();
    script(&mut t, 0, class, "code", source);
    let options = Options::default();
    prepare(&t, &options, &Limits::default()).unwrap().report
}
#[test]
fn player_scripts_setting_movement_give_the_suggested_limits() {
    let r = movement_report(
        "LocalScript",
        "local h = script.Parent.Humanoid\nh.WalkSpeed = 23\nh[\"JumpPower\"] = 100;\nh.WalkSpeed = 20\n",
    );
    assert!(
        r.contains("scripts/code.client.lua:2: WalkSpeed = 23\n"),
        "{r}"
    );
    assert!(
        r.contains("scripts/code.client.lua:3: JumpPower = 100\n"),
        "{r}"
    );
    assert!(
        r.contains("scripts/code.client.lua:4: WalkSpeed = 20\n"),
        "{r}"
    );
    assert!(r.contains("Suggested walk speed limit: 23\n"), "{r}");
    assert!(r.contains("Suggested jump power limit: 100\n"), "{r}");
}
#[test]
fn movement_values_the_scan_cannot_read_are_listed_for_checking() {
    let r = movement_report(
        "ModuleScript",
        "h.WalkSpeed = Constants.Speed\nh.WalkSpeed = 8 * 4\nh.JumpPower = 0x40\nh.WalkSpeed = 10\n",
    );
    for line in 1..=2 {
        assert!(
            r.contains(&format!(
                "scripts/code.lua:{line}: WalkSpeed = a value the scan cannot read\n"
            )),
            "{r}"
        );
    }
    assert!(
        r.contains("scripts/code.lua:3: JumpPower = a value the scan cannot read\n"),
        "{r}"
    );
    assert!(r.contains("scripts/code.lua:4: WalkSpeed = 10\n"), "{r}");
    assert!(
        r.contains("Suggested walk speed limit: the default (16), as no larger number was found\n"),
        "{r}"
    );
    assert!(
        r.contains("Suggested jump power limit: the default (50), as no larger number was found\n"),
        "{r}"
    );
}
#[test]
fn server_scripts_comparisons_and_comments_set_no_movement() {
    for (class, code) in [
        ("Script", "h.WalkSpeed = 40\n"),
        ("LocalScript", "if h.WalkSpeed == 40 then end\n"),
        ("LocalScript", "-- h.WalkSpeed = 40\n"),
        ("LocalScript", "local s = 'h.WalkSpeed = 40'\n"),
        ("LocalScript", "WalkSpeed = 40\n"),
    ] {
        let r = movement_report(class, code);
        assert!(!r.contains("WalkSpeed = 40"), "{code}: {r}");
        assert!(
            r.contains("Suggested walk speed limit: the default (16)"),
            "{code}: {r}"
        );
    }
}

#[test]
fn unreadable_column_lists_class_property_and_type() {
    let mut bytes = include_bytes!("../../place_reader/tests/fixtures/all-values.rbxl").to_vec();
    let offset = bytes.windows(3).position(|s| s == b"v1\x01").unwrap();
    bytes[offset + 2] = 255;
    let limits = Limits::default();
    let t = place_reader::read(&bytes, &limits).unwrap();
    let r = prepare(&t, &Options::default(), &limits).unwrap().report;
    assert!(r.contains("Skipped column Folder.v1 (type 0xff)"));
}

#[test]
fn module_movement_uses_class_even_with_server_suffix() {
    let mut t = tree();
    script(&mut t, 0, "ModuleScript", "Run.server", "h.WalkSpeed = 32");
    script(&mut t, 0, "Script", "Run.client", "h.WalkSpeed = 64");
    let options = Options::default();
    let r = prepare(&t, &options, &Limits::default()).unwrap().report;
    assert!(r.contains("scripts/Run.server.lua:1: WalkSpeed = 32"));
    assert!(r.contains("Suggested walk speed limit: 32\n"));
    assert!(!r.contains("WalkSpeed = 64"));
}
