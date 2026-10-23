# pinky-port

pinky-port converts Roblox place and model files into an editable Pinky
project folder. It is not affiliated with or endorsed by Roblox Corporation.
It reads binary and XML files, keeps the objects and properties represented
by its reader, and extracts Script, LocalScript, and ModuleScript sources
without changing their bytes. It does not execute or translate the scripts.

Build with Rust 1.98.1 using
`cargo +1.98.1 build --offline --locked --release`.
There are no external dependencies. Cargo.lock contains only the workspace
packages. The executable is `target/release/pinky-port`.

Run `pinky-port <place file> <output folder> [--supply ID=FILE]...
[--skip ID]... [--skip-all] [--confirm-rights]`.
For example, `pinky-port game.rbxl project --supply 123=image.png
--skip 456 --confirm-rights` creates a project with the supplied image and
records the skipped asset. Quote an argument if its filename contains spaces.

Without `--confirm-rights`, the tool prints its findings, writes nothing,
and exits with status 2. With that option it records that the creator owns
the content or has the rights to it, writes the project, and exits with
status 0. An error prints one line and exits with status 1. There are no
prompts or colours. Unresolved assets can remain marked `needs-file`.
A supplied file takes precedence over `--skip-all`; supplying and explicitly
skipping the same ID is an error. Unknown IDs and duplicate supplies are
errors. Supply IDs are unsigned decimal integers; leading zeroes are removed.

The folder contains `place.xml`, `assets.tsv`, `report.txt`, and, when used,
`scripts/` and `assets/`. The XML root is `<pinky version="1" era="e1">`.
Items nest their children, property names are preserved, and referents are
R1, R2, and so on in depth-first tree order. Shared strings and network asset
blobs are inline BinaryString base64. Content URIs use a `url` child;
Content object references use an `object` child containing a referent.
Standalone EnumItem values use `Type` and `Value` children. Attributes, tags,
and material colors use their binary encodings inside BinaryString.
There are no metadata or shared-string sections. Unrepresentable XML control
characters are refused. Unknown property names are preserved; unknown value
types that the reader discards cannot be recovered by the writer.

Scripts follow their ancestor names beneath `scripts/`, ending in
`.server.lua`, `.client.lua`, or `.lua`. Unsafe filename characters and
reserved device names are replaced, names are shortened to 100 UTF-8 bytes
without splitting a character, and collisions, including case collisions,
receive numbered suffixes. The suffix and extension are added after shortening.

The tab-separated asset list has `id`, `kind`, `file`, `where`, and `status`
columns. It lists property references and script candidates, with at most
20 object paths per row. Status is `builtin`, `supplied`, `skipped`,
`needs-file`, or `in-script`. Numeric IDs found only through script scanning
remain advisory; script rows are separate from property rows for the same ID.
An asset used with conflicting property kinds is classified as `other`.
Non-numeric Content addresses are retained for review and can be skipped.
Supplied assets are copied as `assets/ID.ext`; allowed extensions are png,
jpg, jpeg, bmp, tga, mesh, obj, ogg, mp3, wav, and anim, ignoring case.
Skipped references stay in the map; the report records the choice.

The report includes counts, unresolved and built-in content, recognised
six-part and fifteen-part character rigs, PackageLink objects, newer script
syntax, code requiring review, the creator's choices, and the tool version.
The tokenizer skips comments and strings when checking syntax. Script asset
candidates are decimal runs of at least six digits, numeric require
arguments, and explicit asset addresses. These scans are advice and cannot prove that code is safe or
compatible. Report fields escape controls and directional formatting characters.

The tool never touches the network, runs other programs, or sends telemetry.
It reads file contents only from the named input and supplied files. It writes
only inside the chosen output folder, refuses non-empty output folders and an
output folder that is a link, refuses an input or supplied file that is a link,
creates every folder inside the project itself, creates files exclusively, and
never overwrites an existing file. Supplied files must be
regular files no larger than 64 MiB. Data structures use fallible reservations
and the reader's limits; total output bytes, including supplied files, are
capped by the decoded-byte limit (1 GiB by default). A failed write may leave
an incomplete folder; inspect it and choose an empty folder for another run.
The output folder's parent must already exist.

These rules work the same on Windows, macOS and Linux. Links in the folders
above the chosen paths are followed, as they are part of your own folder layout.
Use a private output folder: another program running as you could still move
or replace folders while the tool writes.

Run the checks with `cargo +1.98.1 test --offline --locked`,
`cargo +1.98.1 clippy --offline --locked --all-targets -- -D warnings`, and
`cargo +1.98.1 build --offline --locked --release`.
On Linux, set `ulimit -v 4000000` before running them. Tests include committed
XML and script goldens, asset and filesystem checks, tokenizer cases, CLI
exit codes, and 20,000 deterministic mutations of fixture trees.

Copyright 2026 steve-anus. Licensed under the Apache License 2.0; see LICENSE.
The adapted rbx-dom code retains its MIT notice in NOTICE and LICENSES.
