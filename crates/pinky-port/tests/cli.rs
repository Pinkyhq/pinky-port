#![forbid(unsafe_code)]
use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "pinky-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}
fn run(input: &Path, output: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pinky-port"))
        .arg(input)
        .arg(output)
        .args(args)
        .output()
        .unwrap()
}
fn input(temp: &Temp) -> PathBuf {
    let p = temp.0.join("place.rbxlx");
    std::fs::write(&p,b"<roblox version=\"4\"><Item class=\"Script\" referent=\"a\"><Properties><string name=\"Name\">../CON</string><ProtectedString name=\"Source\">loadstring('text')\nrequire(123456)</ProtectedString><Content name=\"Texture\"><url>rbxassetid://1</url></Content></Properties></Item></roblox>").unwrap();
    p
}
#[test]
fn dry_run_exits_two_prints_findings_and_writes_nothing() {
    let temp = Temp::new();
    let input = input(&temp);
    let output = temp.0.join("out");
    let result = run(&input, &output, &[]);
    assert_eq!(result.status.code(), Some(2));
    assert!(result.stderr.is_empty());
    assert!(!output.exists());
    let report = String::from_utf8(result.stdout).unwrap();
    for s in [
        "Summary",
        "Objects: 1",
        "Scripts: 1",
        "Assets needing a decision",
        "Scripts to review",
        "loadstring",
        "numeric require",
    ] {
        assert!(report.contains(s));
    }
    assert_eq!(std::fs::read_dir(&temp.0).unwrap().count(), 1);
}
#[test]
fn confirmed_conversion_copies_and_skips_with_exact_exit_codes() {
    let temp = Temp::new();
    let input = input(&temp);
    let supply = temp.0.join("image.png");
    std::fs::write(&supply, b"image").unwrap();
    let choice = format!("1={}", supply.display());
    let out = temp.0.join("supplied");
    let result = run(&input, &out, &["--confirm-rights", "--supply", &choice]);
    assert_eq!(result.status.code(), Some(0), "{:?}", result);
    assert_eq!(std::fs::read(out.join("assets/1.png")).unwrap(), b"image");
    for (name, args) in [
        ("skip", vec!["--confirm-rights", "--skip", "1"]),
        ("skip-all", vec!["--confirm-rights", "--skip-all"]),
        ("undecided", vec!["--confirm-rights"]),
    ] {
        let out = temp.0.join(name);
        let result = run(&input, &out, &args);
        assert_eq!(result.status.code(), Some(0));
        let tsv = std::fs::read_to_string(out.join("assets.tsv")).unwrap();
        assert!(tsv.contains(if name == "undecided" {
            "needs-file"
        } else {
            "skipped"
        }));
    }
}
#[test]
fn nonempty_output_and_linked_output_folders_are_refused() {
    let temp = Temp::new();
    let input = input(&temp);
    let output = temp.0.join("out");
    std::fs::create_dir(&output).unwrap();
    std::fs::write(output.join("keep"), b"unchanged").unwrap();
    let result = run(&input, &output, &["--confirm-rights"]);
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(std::fs::read(output.join("keep")).unwrap(), b"unchanged");
    assert_eq!(std::fs::read_dir(&output).unwrap().count(), 1);
    #[cfg(unix)]
    {
        let empty = temp.0.join("empty");
        std::fs::create_dir(&empty).unwrap();
        let link = temp.0.join("link");
        std::os::unix::fs::symlink(&empty, &link).unwrap();
        let result = run(&input, &link, &["--confirm-rights"]);
        assert_eq!(result.status.code(), Some(1));
        assert_eq!(std::fs::read_dir(&empty).unwrap().count(), 0);
        // A link above the output folder is part of the creator's own folder layout: the project goes where it points.
        let result = run(&input, &link.join("nested"), &["--confirm-rights"]);
        assert_eq!(result.status.code(), Some(0));
        assert!(empty.join("nested").join("place.xml").is_file());
    }
}
#[test]
fn hostile_names_remain_under_the_output_folder() {
    let temp = Temp::new();
    let input = temp.0.join("hostile.rbxlx");
    std::fs::write(&input,b"<roblox version=\"4\"><Item class=\"Folder\" referent=\"a\"><Properties><string name=\"Name\">..</string></Properties><Item class=\"Script\" referent=\"b\"><Properties><string name=\"Name\">/absolute/../../escape</string><ProtectedString name=\"Source\">return 1</ProtectedString></Properties></Item><Item class=\"LocalScript\" referent=\"c\"><Properties><string name=\"Name\">CON</string><ProtectedString name=\"Source\">return 2</ProtectedString></Properties></Item></Item></roblox>").unwrap();
    let out = temp.0.join("out");
    let result = run(&input, &out, &["--confirm-rights"]);
    assert_eq!(result.status.code(), Some(0));
    assert_eq!(
        std::fs::read(out.join("scripts/__/\u{5f}absolute_.._.._escape.server.lua")).unwrap(),
        b"return 1"
    );
    assert_eq!(
        std::fs::read(out.join("scripts/__/_.client.lua")).unwrap(),
        b"return 2"
    );
    assert_eq!(std::fs::read_dir(&temp.0).unwrap().count(), 2);
}
#[test]
fn errors_are_single_lines_without_input_control_characters() {
    let temp = Temp::new();
    let input = input(&temp);
    for args in [
        vec!["--unknown\n\u{1b}"],
        vec!["--skip"],
        vec!["--supply", "../x=bad.exe", "--confirm-rights"],
    ] {
        let result = run(&input, &temp.0.join("out"), &args);
        assert_eq!(result.status.code(), Some(1));
        let error = String::from_utf8(result.stderr).unwrap();
        assert_eq!(error.lines().count(), 1);
        assert!(!error.contains('\u{1b}'));
        assert!(!temp.0.join("out").exists());
    }
}

#[test]
fn current_empty_directory_can_be_the_output() {
    let temp = Temp::new();
    let input = input(&temp);
    let output = temp.0.join("empty");
    std::fs::create_dir(&output).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_pinky-port"))
        .current_dir(&output)
        .arg(input)
        .arg(".")
        .arg("--confirm-rights")
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    assert!(output.join("place.xml").is_file());
}
