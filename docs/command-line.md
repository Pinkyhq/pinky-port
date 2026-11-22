# Command line

```
pinky-port <place file> <output folder> [--supply ID=FILE]... [--skip ID]... [--skip-all] [--place-id NUMBER] [--confirm-rights]
```

| Option | What it does |
|---|---|
| `--supply ID=FILE` | Use `FILE` for asset number `ID`. It is copied into the project as `assets/ID.ext`. |
| `--skip ID` | Leave asset `ID` without a file on purpose. The reference stays in the map; the report records the choice. |
| `--skip-all` | Skip every asset you have not supplied. A supplied file still wins over `--skip-all`. |
| `--place-id NUMBER` | The game's own place number (1 to 2147483647). Pinky gives it to the game as `game.PlaceId`, so scripts that compare `game.PlaceId` with the game's own numbers keep working. Without it, the game gets the number Pinky's host gives it. |
| `--confirm-rights` | Confirm that you made the content or have the rights to it, and write the project. |

## Exit status

| Status | Meaning |
|---|---|
| 0 | The project was written (`--confirm-rights` was given). |
| 1 | An error. One line explains it. |
| 2 | No `--confirm-rights`: the report was printed and nothing was written. |

There are no prompts and no colours, so the tool works in scripts.

## Rules for asset numbers and files

* IDs are unsigned decimal numbers; leading zeroes are removed.
* Supplying and skipping the same ID is an error, as are unknown IDs and supplying one ID twice.
* Supplied files must be regular files (not links) of at most 64 MiB, with one of these extensions, in any case:
  `png`, `jpg`, `jpeg`, `bmp`, `tga`, `mesh`, `obj`, `ogg`, `mp3`, `wav`, `anim`.
* Assets you neither supply nor skip stay marked `needs-file` in `assets.tsv`.

## Files and folders

* The tool reads file contents only from the input and the supplied files, and writes only inside the output
  folder. It never touches the network, runs other programs or sends telemetry.
* The output folder's parent must already exist. The output folder must be empty (or not exist yet) and must not be
  a link; the input and supplied files must not be links either.
* The tool creates every folder inside the project itself, creates each file new and never overwrites one.
* Links in the folders above the paths you give are followed, since they are part of your own folder layout. Use a
  private output folder: another program running as you could still move or replace folders while the tool writes.
* Every data structure is reserved within the reader's limits. The total written, supplied files included, is capped
  by the decoded-data limit (1 GiB by default).
* If writing fails partway, the folder may be incomplete: look at it, then run again into an empty folder.

These rules work the same on Windows, macOS and Linux.
