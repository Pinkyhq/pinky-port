use crate::{
    Error, Layout, Options, Script, VERSION,
    assets::{Asset, locations},
    bounded::{Budget, Buf, escaped},
    scripts::Analysis,
};
use place_reader::{Tree, tree::Warning};

fn rigs(b: &mut Buf<'_>, tree: &Tree, layout: &Layout) -> Result<(), Error> {
    const SIX: [&str; 6] = [
        "Head",
        "Torso",
        "Left Arm",
        "Right Arm",
        "Left Leg",
        "Right Leg",
    ];
    const FIFTEEN: [&str; 15] = [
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
    ];
    for &id in &layout.order {
        let i = tree.get(id).ok_or(Error("invalid object"))?;
        if i.class != "Model"
            || !i
                .children
                .iter()
                .any(|&id| tree.get(id).is_some_and(|i| i.class == "Humanoid"))
        {
            continue;
        }
        for (names, kind) in [
            (SIX.as_slice(), "six-part"),
            (FIFTEEN.as_slice(), "fifteen-part"),
        ] {
            if names.iter().all(|name| {
                i.children.iter().any(|&id| {
                    tree.get(id).is_some_and(|i| {
                        i.name == *name
                            && matches!(
                                i.class.as_str(),
                                "Part"
                                    | "MeshPart"
                                    | "UnionOperation"
                                    | "WedgePart"
                                    | "CornerWedgePart"
                                    | "TrussPart"
                            )
                    })
                })
            }) {
                b.display(format_args!("{kind}: "))?;
                b.text(layout.paths.get(id).ok_or(Error("invalid path"))?)?;
                b.text("\n")?;
            }
        }
    }
    Ok(())
}
pub(crate) fn render(
    tree: &Tree,
    layout: &Layout,
    scripts: &[Script<'_>],
    analysis: &Analysis<'_>,
    assets: &[Asset],
    options: &Options,
    cx: &Budget,
) -> Result<String, Error> {
    let mut b = Buf::new(cx);
    b.display(format_args!(
        "Summary\nObjects: {}\nScripts: {}\nAssets: {}\n",
        layout.order.len(),
        scripts.len(),
        assets.len()
    ))?;
    for status in ["builtin", "supplied", "skipped", "needs-file", "in-script"] {
        b.display(format_args!(
            "  {status}: {}\n",
            assets.iter().filter(|a| a.status == status).count()
        ))?;
    }
    for warning in &tree.warnings {
        match warning {
            Warning::DecimalBytes => b.text(
                "Some characters in this file are written as numbers that can be read in two ways. Check names and texts with accents or symbols.\n",
            )?,
            Warning::EmbeddedContent { object, property } => {
                b.text("Unresolved embedded content at ")?;
                b.text(layout.paths.get(*object).ok_or(Error("invalid path"))?)?;
                b.text(".")?;
                escaped(&mut b, property)?;
                b.text(" was left empty.\n")?;
            }
            Warning::SkippedColumn { class, property, ty } => {
                b.text("Skipped column ")?;
                escaped(&mut b, class)?;
                b.text(".")?;
                escaped(&mut b, property)?;
                b.display(format_args!(" (type {ty:#04x})\n"))?;
            }
        }
    }
    for (title, status) in [
        ("Assets needing a decision", "needs-file"),
        ("Built-in content used", "builtin"),
    ] {
        b.display(format_args!("\n{title}\n"))?;
        for a in assets.iter().filter(|a| a.status == status) {
            escaped(&mut b, &a.id)?;
            b.display(format_args!(" ({}) — ", a.kind))?;
            locations(&mut b, a)?;
            b.text("\n")?;
        }
    }
    b.text("\nRecognized character rigs\n")?;
    rigs(&mut b, tree, layout)?;
    b.text("\nPackages\n")?;
    for &id in &layout.order {
        if tree.get(id).is_some_and(|i| i.class == "PackageLink") {
            b.text(layout.paths.get(id).ok_or(Error("invalid path"))?)?;
            b.text("\n")?;
        }
    }
    b.text("\nMovement set by player scripts\nA character moves at these values only up to the game's limits: walk speed 16 and jump power 50 unless\nthe game sets higher ones. Values set by server scripts have no limit. Check the lines whose value the scan\ncannot read: a larger value there needs a larger limit.\n")?;
    for m in &analysis.movement {
        escaped(
            &mut b,
            &scripts.get(m.script).ok_or(Error("invalid script"))?.file,
        )?;
        b.display(format_args!(":{}: {} = ", m.line, m.property))?;
        b.text(m.value.unwrap_or("a value the scan cannot read"))?;
        b.text("\n")?;
    }
    for (property, name, default) in [
        ("WalkSpeed", "walk speed", 16.0),
        ("JumpPower", "jump power", 50.0),
    ] {
        let largest = analysis
            .movement
            .iter()
            .filter(|m| m.property == property)
            .filter_map(|m| Some((m.value?, m.value?.parse::<f64>().ok()?)))
            .fold(None, |best: Option<(&str, f64)>, v| match best {
                Some(b) if b.1 >= v.1 => Some(b),
                _ => Some(v),
            });
        match largest {
            Some((text, value)) if value > default => {
                b.display(format_args!("Suggested {name} limit: {text}\n"))?;
            }
            _ => b.display(format_args!(
                "Suggested {name} limit: the default ({default}), as no larger number was found\n"
            ))?,
        }
    }
    for (title, syntax) in [
        ("Scripts using newer syntax", true),
        ("Scripts to review", false),
    ] {
        b.display(format_args!("\n{title}\n"))?;
        for f in analysis.findings.iter().filter(|f| f.syntax == syntax) {
            escaped(
                &mut b,
                &scripts.get(f.script).ok_or(Error("invalid script"))?.file,
            )?;
            b.display(format_args!(":{}: {}\n", f.line, f.reason))?;
        }
    }
    b.text("\nCreator confirmation and choices\n")?;
    b.text(if options.confirm_rights {
        "The creator confirmed they own the content or have the rights to it.\n"
    } else {
        "Rights have not been confirmed. No project has been written.\n"
    })?;
    b.display(format_args!("Skip all: {}\n", options.skip_all))?;
    for id in &options.skips {
        b.text("Requested skip: ")?;
        escaped(&mut b, id)?;
        b.text("\n")?;
    }
    for a in assets
        .iter()
        .filter(|a| matches!(a.status, "supplied" | "skipped"))
    {
        escaped(&mut b, &a.id)?;
        b.display(format_args!(": {}", a.status))?;
        if !a.file.is_empty() {
            b.text(" -> ")?;
            escaped(&mut b, &a.file)?;
        }
        b.text("\n")?;
    }
    b.text("\nScript scans are advice, not a guarantee that code is safe or compatible.\nScript asset candidates are decimal runs of at least six digits, numeric require arguments, or explicit asset addresses.\n")?;
    b.display(format_args!("\nTool version\npinky-port {VERSION}\n"))?;
    b.string()
}
