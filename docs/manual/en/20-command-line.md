# 20. Command Line and Scripts

[Contents](README.md) · Previous: [19. Keyboard Shortcuts](19-shortcuts.md#19-keyboard-shortcuts) · Next: [21. Using DiscCraft from AI Agents (MCP)](21-mcp.md#21-using-disccraft-from-ai-agents-mcp)

> **In this chapter**
>
> - Create and build projects from the command line
> - Check the structure of a built disc

You can perform the same operations as in the GUI using `disccraft-cli` (building, inspecting projects, running
scripts). On Windows it is in the folder of `disccraft.exe` (`C:\Program Files\DiscCraft` when installed); for macOS it is
a download of its own (`disccraft-cli-…-macos-universal.zip`); the Linux packages install it as a command, and the
AppImage runs it with `disccraft-cli` as its first argument.

```
disccraft-cli commands [--json]
disccraft-cli exec <project.dcproj> <command> [params-json] [--replace]
disccraft-cli run <project.dcproj> <script.jsonl> [--replace]
disccraft-cli inspect <project.dcproj> [--json]
disccraft-cli build <project.dcproj> --out <dir>
disccraft-cli build <project.dcproj> --iso <file> [--cache <dir>] [--audio-language ja] [--fit]
disccraft-cli build <project.dcproj> --ddp <dir>
disccraft-cli build-from <disc folder | .iso> --iso <file> | --out <dir> | --ddp <dir> [--name <name>]
disccraft-cli bd-chapters <D: | disc folder | .mpls> [--playlist 1 | --all] [--json | --ogm]
disccraft-cli check-disc <disc folder | .iso | DDP folder> [--streams] [--json] [--format dvd | bd]
disccraft-cli disc-info [--recorder E:]
disccraft-cli --version
```

- `commands` lists the engine commands (ID, display name, menu location, shortcut, parameters). Use `--json` for JSON
  output. The same list is in [25. Command Reference](25-commands.md#25-command-reference)
- `exec` runs a single command and outputs the result as JSON. Its changes are saved to the project's file: the one
  named on the command line, and after `file.saveAs` the new one.
- `run` executes a JSON Lines script. Each line is one command in the format `{"command": "...", "params": {...}}`.
  Lines starting with `#` or `//` are ignored. A script may be up to 16 MB. What has changed at the end is saved to the file of the
  project the script is in then: after `file.open` or `file.saveAs` that one, not the one named on the command line.
  `file.open` and `file.new` in a script drop unsaved changes, so put a `file.save` before them. A line that fails
  stops the script with an error that names it (`error: line 5: missing parameter "name"`, exit code 1), and the
  changes the lines before it made are not saved (what a `file.save` or a build before it wrote stays).
- When another program (another `run`, the window) saved the project's file after `exec` or `run` opened it, nothing is
  written: it ends with an error that says so and what to do (`‹path›: another program saved the project's file after
  DiscCraft opened it here (‹n› bytes then, ‹n› now), so the changes were not written: run again …`). Run it again to
  work on the file as it is now, or give `--replace` to save over the other program's changes. In a script, `file.save`
  and `file.saveAs` to the project's own file are refused the same way, and saved over with `"replace": true`
  ([25.1](25-commands.md#251-projects-file)). A file whose time alone moved is saved without an error.
- `inspect` provides a project summary (use `--json` for the JSON of `project.inspect`).
- `build` creates a folder with `--out`, an image with `--iso`, or a DVD DDP Image in that folder with `--ddp`. Use
  `--cache` to specify the location for converted assets, and `--audio-language` to specify the language (ISO 639-1) for
  audio tracks without a language tag. When a drive it writes to has less room than the disc and the conversions take, a
  warning on the standard error says so before the build starts (`warning: the build needs about 23000 MiB, …`). The need
  is an estimate, so the build goes on. A video with more pictures a second than its Blu-ray format shows is named in the
  same way, with the format that fits ([12. Checking the Project](12-check.md#12-checking-the-project)). So are the errors
  a disc can be made with, such as a link to an item that no longer exists: the build goes on, as with **Ignore and
  Continue** in the window. So is a disc of the other kind made before in the folder `--out` builds in (a DVD's
  `VIDEO_TS` and `AUDIO_TS` where a Blu-ray is built, a Blu-ray's `BDMV` and `CERTIFICATE` where a DVD is: `warning:
  ‹folder› holds a DVD made before (VIDEO_TS) beside the Blu-ray built there: …`): the build leaves it as it is
  ([14.6](14-build.md#146-about-output)). An image of the other kind at the `--iso` file is not replaced: the build stops at
  its start with an error (`… the image there is a DVD's, which a Blu-ray Disc build does not replace …`), as in the window
  ([14.2](14-build.md#142-destination)); one of the same kind is replaced. When the disc that came out is larger than the project's capacity, a warning
  after the build says so with both sizes (`warning: the disc was made, but takes 4800000000 bytes, more than the
  4700000000 bytes of the disc chosen: …`); the disc stays, and the build ends well (exit code 0). When DiscCraft chose
  the bit rate of video on it, a note says what lower rate makes it fit (`note: building again with --fit lowers the bit
  rate DiscCraft chose for the video from 6740 to 6340 kbit/s, so that the disc fits`). With `--fit`, the build is made
  again at that rate (at most twice), as **Build Again to Fit** does in the window
  ([14.6](14-build.md#146-about-output)). A DVD image or DDP image larger than a dual-layer DVD is not made: the build
  ends with an error that says its size (exit code 1), the same note follows it, and `--fit` builds it again as well. While the lower rate is used for the project, each build says so (`note: the
  bit rate DiscCraft chose for the video is lowered to take 1 MiB off the disc, as a build came out larger than the disc
  (built again once); …`), and `exec <project.dcproj> disc.forgetFit` takes it back.
- `build-from` makes a disc from a disc made before, without a project (as the Build panel's **Source**: [14.6](14-build.md#146-about-output)): from a disc folder (a folder holding `VIDEO_TS` or `BDMV`, that folder, or a drive) an image with `--iso` or a DVD's DDP image with `--ddp`; from an image (`.iso`) a disc folder with `--out` or a DVD's DDP image with `--ddp`. A DVD or a Blu-ray, as the source is. `--name` gives the volume name of an image made from a folder (else it is made from the image's file name). A folder made from an image in a folder that holds a disc of the other kind made before leaves it as it is, and a warning says so after the build, as `build` does
- `bd-chapters` lists Blu-ray playlists (length, number of chapters, clips) and the chapters of the longest main
  playlist (start times and lengths).

  > **Details**
  >
  > - You can specify a disc in a drive (`D:`), a disc folder, its `BDMV` or `PLAYLIST` folder, or a single `.mpls`
  >   file.
  > - Use `--playlist 2` for other playlists, `--all` for chapters of all playlists, `--json` for all data in seconds as
  >   JSON, and `--ogm` for the OGM chapter file format (`CHAPTER01=00:00:00.000`).
  > - This is useful when placing chapter points at the same positions as on a Blu-ray with the same video.
  > - Only playlists are read (playlists on encrypted discs are not encrypted, but their video cannot be used).
- `check-disc` checks the structure of a built DVD-Video or Blu-ray (HDMV) disc before you play or burn it. It reads
  the disc as it was built, without the project, and lists every broken reference or bound it finds with the file and
  the object in it. It exits with 1 when there is an error, so a script can stop there. Nothing is written.

  > **Details**
  >
  > - You can give the folder the disc was built into, its `VIDEO_TS` or `BDMV` folder, an image (`.iso`) or a DDP
  >   image's folder. An image is read in place, and its files are named as in the folder (`VIDEO_TS/VTS_01_0.IFO`,
  >   `BDMV/PLAYLIST/00001.mpls`).
  > - DVD-Video: each IFO and its BUP (there, the same, their own size against the file, every table inside it), the
  >   title sets `VIDEO_TS.IFO` lists, each title's title set, title number and chapter count, the programs and cells
  >   of each PGC (each cell inside its VOB files, on a VOBU start with the NAV pack of its VOB and cell), the VOBU and
  >   time maps, the jumps and links of the commands and menu buttons (titles, menus, PGCs, programs, lines, buttons),
  >   and in an image where each title set and VOB lies.
  > - Blu-ray: `index.bdmv`, `MovieObject.bdmv`, each playlist and clip information file (there, every block inside
  >   the file, the same as its copy under `BACKUP`), First Playback and Top Menu to a movie object or to none
  >   (0xFFFF, as Encore writes a disc whose First Play stops or whose Title Button is not set), each title to a
  >   movie object, the
  >   commands' movie objects, titles, playlists and marks, each play item's clip information and stream file and its
  >   IN and OUT inside the clip, each chapter mark inside its play item, each stream file as long as its clip says,
  >   the menus' buttons (default buttons, neighbors, pictures and commands), and whether the buttons of a menu that plays
  >   again from a mark reach a player that starts to read there.
  > - `--streams` also reads the video of every stream file of a Blu-ray to its end (it takes about as long as copying
  >   the disc) and checks H.264 and MPEG-2 against what a player's decoder needs: the parameter sets, messages,
  >   access unit delimiter and slices of each picture and where a player can start (a parameter set changes only
  >   where an IDR picture starts anew), the profile and the level's limits, the pictures a decoder keeps (and that
  >   their number and the size of a frame stay the same where a part of a title starts while pictures wait to be
  >   shown), the buffer the stream says it needs (said all through the stream, or nowhere; where a parameter set
  >   says another, it is counted on with that one from there, as H.264 C.1.1 does, and a warning says where), the
  >   times (every picture up to an IDR picture is shown before those from it on, and pictures are as far apart as a fixed frame rate
  >   says), and the buffers the packets go through as they arrive. For each stream file it prints what the video is, how fast it
  >   comes and how full the buffers get. In a DVD it reads the video of every VOB to its end, and checks each sequence header
  >   against the video attributes of its VOBS (the disc's menus' for `VIDEO_TS.VOB`, a title set's menus' for `VTS_xx_0.VOB`,
  >   its titles' for `VTS_xx_1.VOB` on): the picture size, the aspect ratio, the frame rate, and MPEG-1 or MPEG-2. A size that
  >   is none of a DVD's and another aspect ratio, frame rate or coding are errors; another of a DVD's sizes (352 or 704 across
  >   where the attributes say 720) is a warning, and so is a sequence header that changes from the one before it. For each
  >   VOBS it prints what its attributes say, how many pictures and sequence headers it has, and the pictures of each kind of
  >   sequence header.
  > - A folder that holds both a DVD (`VIDEO_TS`) and a Blu-ray (`BDMV`), as a Blu-ray built where a DVD was leaves it,
  >   is checked as the DVD-Video, or as the Blu-ray with `--format bd` (`--format` changes nothing for a folder or an
  >   image of one disc). A warning `two-discs` says that both are there and which of them was checked, as the
  >   `Format:` line (in `--json`, `format`) does.
  > - Each problem is an error or a warning, with a kind (`missing-file`, `truncated`, `parse`, `backup`,
  >   `reference`, `range`, `size`, `layout`, `not-a-disc`, `two-discs`, `unreadable` (an image that cannot be read);
  >   with `--streams` also `headers`, `level`, `buffer`, `timing`, `transport`) and the numbers that failed, for example
  >   `error   [range] BDMV/PLAYLIST/00000.mpls, mark 2: at 135000 (45 kHz), outside play item 1's IN 0 to OUT 90000`.
  >   `--json` prints the same as JSON (`checked`, `streams` with `file` and `facts`, then `problems` with `severity`,
  >   `kind`, `file`, `object` and `message`).
  > - A project file (`.dcproj`) given is said to be one (`not-a-disc`): build it, then check the folder or the image
  >   it was built into.
  > - A disc that passes has the structures listed above right. Whether a player plays it is a separate check
  >   ([13. Previewing](13-preview.md#13-previewing) and a player), and so is whether a written disc reads back the
  >   same as its image (`verify`, in [14. Building](14-build.md#14-building)).
  > - A DVD made by another tool is read within the format's range too (its tables in another order, title set menus
  >   with their `VTS_xx_0.VOB`, other values in the cell and subpicture stream fields, other audio and video
  >   attributes, a VMGM of commands only without `VIDEO_TS.VOB`, cell commands, a menu highlight's button groups in
  >   any arrangement, which DiscCraft does not write).
  >   Structures DiscCraft does not handle (cells of several angles, for example) are reported as `parse` errors.
  >   Jumps into a title set (to its menus and titles) and to the VMGM's title menu are checked for a target too, and
  >   so is the cell command a cell names. Such a disc also plays from its title set's menus in the preview (`path` of
  >   `preview.open`), and the cell commands run when a title is finished (`finish`) or a menu runs out.
- `disc-info` outputs information reported by the drive about the disc in the recorder: media IDs for DVD+R and DVD+RW,
  whether it is blank, appendable, or closed, the number of sessions, start and size per track, whether space is
  reserved, if it is empty, the next write position, the last written sector, and for dual-layer discs, layer 0 (a
  previous interrupted write might exist on a blank DVD+R DL), and for rewritable discs, the sizes that the drive can
  format them to. Nothing is written. Use this to check what remains on a
  disc that failed to write (Windows. `recorders` and `burn` are described in [Building](14-build.md#14-building)).
- `recorders`, `burn`, `verify` and `disc-info` are Windows only for now. On macOS and Linux they say
  `` writing discs is not available on this system yet: build a folder (`build --out`) or a disc image (`build --iso`), and write it to a disc with other software ``
  (`recorders` with exit code 0, the others with 1). Build with `build --out` or `build --iso`, and write the result
  with other disc-writing software.
- `exec`, `run`, `build`, `disc-label` and `mcp` (without `--bridge`) keep what they learn of media files (their
  lengths, their indexes, the sound taken out of them; how large the video of a menu whose still picture plays under a
  sound is) in the window's media cache, so that neither the next run nor the
  window reads them again: the folder chosen in Preferences ▸ Media ([18.5](18-preferences.md#185-media)), else the one
  beside the settings, with the same limits on its size and the same **Clean**. The settings are read and never written.
  The window and the command line may use the cache at the same time. `--no-media-cache` (or `DISCCRAFT_NO_MEDIA_CACHE=1`
  in the environment) keeps nothing and reads each file again; the disc is the same, byte for byte, either way. When the
  folder cannot be made or written to, the command goes on without it, as before. `inspect`, `check-disc`, `disc-info`
  and the other commands do not use it, and the `--cache` of `build` is another folder (its conversions).
- `--version` says which DiscCraft this is, as **Help ▸ About DiscCraft** does in the window: the release
  (`disccraft-cli 0.1.0-alpha.29`, for example), or `0.1.0 (development build)` for one built from the source. Put it in
  a report of a problem ([23.4](23-troubleshooting.md#234-reporting-and-new-versions)).
