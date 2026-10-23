# pinky-port

Imports games made for Roblox into Pinky projects. Not affiliated with or
endorsed by Roblox Corporation.

A creator saves their own game to a place file (`.rbxl` or `.rbxlx`) and runs
the tool offline. It writes a Pinky project folder:

- the map as readable text,
- the scripts as Lua files, unchanged,
- a list of every asset the game uses, for the creator to supply,
- a report of what could not be imported.

Pinky's editor turns the folder into a game.

The tool never contacts any online service.

## Licence

Copyright 2026 steve-anus. Licensed under the Apache License 2.0, see
`LICENSE`.
