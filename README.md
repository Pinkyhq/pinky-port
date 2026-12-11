# pinky-port

pinky-port turns a Roblox place or model file (`.rbxl`, `.rbxlx`, `.rbxm`, `.rbxmx`) into a Pinky project: a plain
folder with the map as readable XML, every script as its own `.lua` file, and a list of the images, sounds and
meshes the game uses. You can open the folder, read it, edit it and keep it in version control.

pinky-port is not affiliated with or endorsed by Roblox Corporation. Roblox™ is a trademark of Roblox Corporation.

## What it does

* Reads binary and XML place and model files, telling them apart by their contents.
* Keeps every object and property its reader understands, including property names it has never seen before.
* Writes every Script, LocalScript and ModuleScript out byte for byte. It never runs, changes or translates them.
* Lists every asset the game refers to (images, sounds, meshes, animations), so you can supply the files you have
  or mark the ones you will skip.
* Writes a report: what was found, what still needs a file, character rigs, suggested walk speed and jump power
  limits, newer script syntax, and code worth a second look.

It never connects to the internet, never runs other programs and never sends anything anywhere.

## Quick start

You need Rust 1.98.1. Build the tool:

```sh
cargo +1.98.1 build --offline --locked --release
```

The program is `target/release/pinky-port`. Run it on a place file first without writing anything:

```sh
pinky-port game.rbxl my-project
```

This prints the report and stops (exit status 2), so you can see what the game uses before anything is written.
When you are ready, supply the files you have, skip the ones you don't, and confirm that the content is yours (or
that you have the rights to it):

```sh
pinky-port game.rbxl my-project --supply 123=image.png --skip 456 --confirm-rights
```

Now `my-project` holds the project. Quote file names that contain spaces.

## What you get

```
my-project/
  place.xml      the map: every object and property, readable and editable
  scripts/       every script as a .lua file, in folders that follow the game's tree
  assets/        the files you supplied, named by asset number (123.png)
  assets.tsv     every asset the game uses and its status
  report.txt     what the tool found and the choices you made
```

The details of each file are in [docs/project-format.md](docs/project-format.md), and every option is in
[docs/command-line.md](docs/command-line.md).

## In a browser

The WebAssembly module in `crates/web` (`pinky-port-web`) runs the same reader and writer with the same limits.

```sh
cargo +1.98.1 build --offline --locked --release -p pinky-port-web --target wasm32-unknown-unknown
```

The module has no imports. It exchanges one request and one response through its memory using the byte formats in
the [crate documentation](crates/web/src/lib.rs). The module never writes files. The page keeps the project.

## Safe to run on files you did not make

Place files from elsewhere can be broken or hostile, so the tool is built to handle them:

* It reads only the input file and the files you supply, and writes only inside the output folder you choose.
* It refuses an output folder that is not empty or is a link, refuses inputs that are links, and never overwrites
  a file.
* Every size and count has a limit (1 GiB of decoded data by default; supplied files up to 64 MiB each), and running
  out of memory is reported as an error instead of a crash.
* The script checks in the report are advice. They point at code worth reading, such as numeric `require` calls and
  asset numbers inside scripts, but they cannot prove that code is safe.

## Building and testing

```sh
cargo +1.98.1 test --offline --locked
cargo +1.98.1 clippy --offline --locked --all-targets -- -D warnings
cargo +1.98.1 build --offline --locked --release
```

pinky-port has no outside dependencies; `Cargo.lock` lists only its own packages. On Linux, run the tests under
`ulimit -v 4000000`. The tests cover the XML and script outputs, assets, the file rules, the tokenizer, the command
line's exit codes, the browser module's byte formats, and deterministic mutations of the test files (50,000 for
the place reader, 20,000 for the project writer).

## Credits

pinky-port's file reader and its XML writer are adapted from [rbx-dom](https://github.com/rojo-rbx/rbx-dom) by the
Rojo developers, the open-source libraries that read and write Roblox's file formats. Thank you to everyone who built
and maintains rbx-dom: this tool would not exist without it.

The adapted code keeps rbx-dom's MIT license ([LICENSES/rbx-dom-MIT.txt](LICENSES/rbx-dom-MIT.txt)). It was changed
to need no outside dependencies, to number objects in a fixed order, and to read hostile files with limits on every
size. [NOTICE](NOTICE) lists exactly which files come from rbx-dom and at which commit.

## License

Copyright 2026 The Pinky Authors. pinky-port is licensed under the Apache License 2.0; see [LICENSE](LICENSE). The parts
adapted from rbx-dom remain under their MIT license as described above.
