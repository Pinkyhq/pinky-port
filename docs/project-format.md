# The project folder

```
my-project/
  place.xml
  scripts/      only when the game has scripts
  assets/       only when you supplied files
  assets.tsv
  report.txt
```

## place.xml

The whole map as XML, rooted at `<pinky version="1" era="e1">`.

* Items nest their children, and property names are kept exactly as found, including names the tool does not know.
  Unreadable value types are dropped. The report lists skipped binary columns by class, property and type number.
* Enum tokens keep item names and empty values for the engine to resolve. Each ColorSequence point stores
  time, red, green, blue and envelope, in that order.
* Referents are `R1`, `R2` and so on, numbered depth first in tree order, so the same file always gives the same
  output.
* Shared strings and network asset blobs are written inline as `BinaryString` base64. There are no metadata or
  shared-string sections.
* Content addresses use a `url` child; Content references to objects use an `object` child holding a referent.
  Embedded `binary` and `hash` content becomes empty. The report identifies each affected object and property.
* A standalone EnumItem value uses `Type` and `Value` children.
* A text saved with a `FontFace` and no `Font` also gets the `Font` item that face stands for (family, weight and
  style as the platform's `Font.fromEnum` gives them); a face with no item, such as a font added later, gets none,
  so the text uses the default font. The `FontFace` itself is kept.
* Attributes, tags and material colors keep their binary encodings inside a `BinaryString`.
* XML control characters that cannot be represented are refused.
* Pinky's editor saves `place.xml` in its own layout: indented, each object's properties sorted by name, the
  settings Pinky uses written out, and only the properties Pinky reads. The first save after porting therefore
  changes most lines and drops the properties Pinky does not use; later saves change only what you edit. If you keep
  the project in version control, open it in the editor and save it once before your first commit. A place opened
  from a file inside the editor is saved in the editor's layout from the start.

## scripts/

Each Script, LocalScript and ModuleScript is a file in folders that follow its ancestors' names:

* `.server.lua` for a Script, `.client.lua` for a LocalScript, `.lua` for a ModuleScript.
* The decoded source is written byte for byte. In XML, adjacent decimal escapes that form a complete UTF-8
  character are read together. Other numeric escapes are Unicode characters. The report flags decimal escapes
  in the range 128 through 255 because both interpretations are possible. CDATA keeps escape text literal.
* Characters that are unsafe in file names and reserved device names are replaced. Names are shortened to 100 UTF-8
  bytes without splitting a character.
* Names that collide, including names differing only in case, get numbered suffixes (`Start (2).lua`). The suffix
  and extension are added after shortening.

## assets.tsv

A tab-separated list with the columns `id`, `kind`, `file`, `where` and `status`:

* One row per asset referenced by a property, naming at most 20 object paths that use it.
* Assets found only inside scripts get their own rows (status `in-script`). Those are advice: script candidates are
  runs of at least six digits, numeric `require` arguments and explicit asset addresses.
* An asset used by properties of different kinds is classed as `other`.
* Addresses that are not numbers are kept for you to review, and can be skipped.

| Status | Meaning |
|---|---|
| `builtin` | ships with the engine; nothing to do |
| `supplied` | you supplied the file; it is in `assets/` |
| `skipped` | you chose to leave it without a file |
| `needs-file` | still needs a file |
| `in-script` | found only inside a script |

## report.txt

* Counts of objects, scripts and assets.
* Unresolved and built-in content.
* Character rigs found: the six-part and the fifteen-part body.
* PackageLink objects.
* Walk speed and jump power set by scripts that can run on the player's computer (LocalScripts and ModuleScripts),
  with a suggested limit for each: the largest plain number found, or the defaults (16 and 50). A character moves
  at a value its player's computer sets only up to the game's limit. Values the scan cannot read, such as a
  constant from another table, are listed for you to check.
* Script syntax newer than the engine's Lua 5.1, found by a tokenizer that skips comments and strings.
* Code worth a second look, such as numeric `require` calls and asset numbers in scripts. These checks are advice
  and cannot prove that code is safe or will work.
* The choices you made and the tool's version.

Control characters and text-direction characters in the report are escaped, so names cannot disguise themselves.
