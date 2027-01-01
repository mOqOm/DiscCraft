English | [日本語](README.ja.md)

<p align="center">
  <img src="assets/app-icon/hicolor/128x128/apps/io.github.mOqOm.DiscCraft.png" width="128" height="128" alt="DiscCraft icon: an engraved beaver on a blue tile">
</p>

<h1 align="center">DiscCraft</h1>

<p align="center">
  <b>DVD and Blu-ray Disc authoring, written in pure Rust, that works the way Adobe Encore did.</b><br>
  Menus, chapters, audio and subtitle tracks, pop-up menus and navigation, converted to what the disc needs<br>
  and written out as a folder, an ISO image or a disc. Open source, and it runs on your computer alone.
</p>

<p align="center">
  <img alt="Pure Rust" src="https://img.shields.io/badge/pure-Rust-b7410e?style=flat-square&logo=rust">
  <img alt="Windows x64: tested" src="https://img.shields.io/badge/Windows%20x64-tested-2f7bf5?style=flat-square">
  <img alt="macOS and Linux: built, not tested" src="https://img.shields.io/badge/macOS%20%C2%B7%20Linux-built%2C%20not%20tested-6b7280?style=flat-square">
  <img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-3a3a3a?style=flat-square">
  <img alt="Status: alpha" src="https://img.shields.io/badge/status-alpha-d69e2e?style=flat-square">
</p>

<p align="center">
  <a href="https://github.com/mOqOm/DiscCraft/releases/latest"><b>Download</b></a> ·
  <a href="docs/manual/en/README.md">User manual</a> ·
  <a href="CHANGELOG.md">What changed</a> ·
  <a href="https://github.com/mOqOm/DiscCraft/issues">Issues</a>
</p>

<br>

<p align="center">
  <img src="docs/images/hero-en.png" alt="DiscCraft with a Blu-ray Disc project open: the main menu, a title over a sunrise with three buttons, in the Menu Viewer; the project's assets on the left; the film's timeline below, with four chapters, an audio track and subtitle tracks in English and Japanese" width="100%">
  <br>
  <sub>A Blu-ray Disc project: the main menu in the Menu Viewer, and the film's timeline with its chapters, its sound and
  two subtitle tracks.<br>Every picture here is DiscCraft's own window, on a sample project made for this page.</sub>
</p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#everything-in-the-box">Everything in the box</a> ·
  <a href="#discs-that-follow-the-specifications">Discs</a> ·
  <a href="#built-for-agents">Agents</a> ·
  <a href="#under-the-hood">Under the hood</a> ·
  <a href="#get-started">Get started</a> ·
  <a href="#downloads">Downloads</a> ·
  <a href="#disccraft-and-the-craft-apps">Craft apps</a>
</p>

<br>

<table>
  <tr>
    <td width="25%" valign="top">
      <h3>Where Encore had it</h3>
      The Project, Menus, Timelines and Build panels, the Monitor, Menu Viewer and Flowchart, the Properties, Layers
      and Library panels, the menu bar and the words of the project check are laid out as Adobe Encore had them. If
      you made discs with Encore, you can start at once.
    </td>
    <td width="25%" valign="top">
      <h3>Discs by the specifications</h3>
      DVD-Video and Blu-ray Disc (BDMV with HDMV menus), written from the public specifications in a clean room.
      The project is checked before the build, the finished disc can be checked without a player, and a written disc
      is read back.
    </td>
    <td width="25%" valign="top">
      <h3>Your files, nothing else to install</h3>
      MP4, MOV, MKV, MXF, transport streams, DV, WAV, FLAC, AC-3, PSD, SVG and subtitle files go straight in. What
      does not fit the disc is converted by the encoders inside DiscCraft: no ffmpeg, no codec packs.
    </td>
    <td width="25%" valign="top">
      <h3>Ready for scripts and agents</h3>
      Each of its 291 commands works the same from the window, the command line, a JSON control channel and an MCP
      server, so a script or an AI agent can make a disc the way you would.
    </td>
  </tr>
</table>

<br>

## Features

The pictures are DiscCraft itself at work on a project made for them: four landscapes drawn from formulas, a film of
them, a main menu, a scenes menu, a pop-up menu and a slideshow.

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/menus-en.png" alt="The Scenes menu in the Menu Viewer: four thumbnails of the chapters, Dawn, The Lake, Dunes and Night Sky, over a night sky with a Main Menu button; the Properties panel and the Layers panel with each button's group" width="100%">
      <br>
      <sub>The scenes menu: a thumbnail for each chapter, with the menu's layers.</sub>
      <h3>Menus</h3>
      Still and motion menus with buttons, highlights and links, default buttons, auto-activate, menu audio, end
      actions and timeouts, and chapter indexes. Start from a library preset (chapter pages over several menus too)
      or from your own PSD files and pictures, and add image and shape layers, drop shadows, guides and vertical text.
      <br><br>
      Menus made in Photoshop come in as PSD files, their buttons found by the layer names, and go back out as
      layered PSD files with editable text. <b>Edit Original</b> opens a menu's PSD in PhotoCraft.
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/timeline-en.png" alt="The film's timeline at the lake: chapter markers 1 to 4, the video and audio clips, and subtitle tracks in English and Japanese; the Monitor above shows the lake with the subtitle The lake is still this morning" width="100%">
      <br>
      <sub>The film's timeline at the lake: chapters, the sound and subtitles in two languages.</sub>
      <h3>Timelines, chapters and subtitles</h3>
      One title from several clips butted together, chapter points, audio tracks in several languages and subtitle
      tracks from SRT, WebVTT, ASS / SSA, SCC, MCC, EBU STL, TTML, SAMI, VobSub and Blu-ray <code>.sup</code> files,
      or from the DVB subtitles, teletext and ARIB captions inside TV recordings.
      <br><br>
      Play it in the Monitor with its sound, trim and move several clips at once, and give each chapter an end
      action. A FilmCraft sequence comes in with its markers as chapter points.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/flowchart-en.png" alt="The Flowchart: the disc goes to the Main Menu, whose buttons Play Film, Scenes and Gallery lead to the film, the Scenes menu and the slideshow; the Scenes menu's buttons lead to the film's chapters" width="100%">
      <br>
      <sub>The Flowchart: from the disc to the main menu, and from each button to where it leads.</sub>
      <h3>Navigation you can see</h3>
      First play, the title button, the remote's menu button, links set with the pick whip, playlists and chapter
      playlists, end actions and overrides, user operations, parental levels and region codes.
      <br><br>
      The Flowchart draws the whole disc from first play, and what nothing leads to yet waits in its Tray.
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/preview-en.png" alt="The Project Preview window showing the disc's main menu from first play, with Play Film highlighted, and the remote's buttons below" width="100%">
      <br>
      <sub>The Project Preview from first play: the main menu, with the remote below.</sub>
      <h3>Try the disc before you build it</h3>
      <b>File ▸ Preview</b> plays the project as a disc on DiscCraft's own DVD and Blu-ray player: the remote's arrows,
      title and menu buttons, audio and subtitle streams, chapters and pause. Titles play with their sound and go on
      to their end actions.
      <br><br>
      Converted video shows the disc's own quality, interlaced video field by field, and the preview can go full screen
      on another display. A disc already built can be played in the Monitor too.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/popup-en.png" alt="The Scene Strip pop-up menu in the Menu Viewer: four chapter thumbnails in a strip along the bottom, over the transparency checks where the title will play; the Pop-up tab of the Properties panel with Set as Blu-ray Pop-up Menu on" width="100%">
      <br>
      <sub>A pop-up menu for the film: a strip of the four scenes that opens over the playing title.</sub>
      <h3>Blu-ray Disc, up to 1080</h3>
      SD and HD titles: 1080p at 23.976 and 24, 720p at 59.94, 50, 23.976 and 24, and 1080i at 59.94 and 50, in
      H.264 or MPEG-2, with PG subtitles and IG menus, always there or popping up over the title, still or moving.
      <br><br>
      H.264 that already fits a Blu-ray goes on as it is, straight from the file. Sound as LPCM up to 7.1 and
      192 kHz, Dolby Digital or DTS. BD-25, BD-50 and BDXL.
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/slideshow-en.png" alt="The Gallery slideshow: four slides of six seconds in the slideshow panel, with the music track and the slideshow options; the Flowchart and the Project panel above" width="100%">
      <br>
      <sub>The gallery: four pictures, six seconds each, over music.</sub>
      <h3>Slideshows</h3>
      Slides from your pictures with Encore's transitions and their options, its sixteen pans with zoom, a soundtrack
      the show can fit to, manual advance, and a slide's name and description as a subtitle.
      <br><br>
      Pictures in PNG, JPEG, PSD, TIFF, HEIC, AVIF, WebP and more come in with the colours their profiles give, and
      SVG drawings are drawn at the size they are shown, so their edges stay sharp.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/quality/smithy-source.png" alt="A detail of the smithy footage: the source" width="49%">
      <img src="docs/quality/smithy-bluray-disccraft.png" alt="The same detail on a Blu-ray Disc made by DiscCraft" width="49%">
      <img src="docs/quality/smithy-bluray-ffmpeg.png" alt="The same detail made by ffmpeg with its defaults" width="49%">
      <img src="docs/quality/smithy-bluray-ffmpeg-best.png" alt="The same detail made by ffmpeg at its best settings" width="49%">
      <br>
      <sub>One frame of a Blu-ray Disc at 8 Mbit/s: the source, DiscCraft (−9.4 %), ffmpeg's defaults (−11.0 %) and
      ffmpeg's best settings (−11.2 %), as the drop in VMAF from the source.<br>Footage: SVT Open Content Video Test
      Suite 2022, © Sveriges Television AB, CC BY 4.0.</sub>
      <h3>Picture quality</h3>
      DiscCraft's own MPEG-2 encoder, and craft-video's H.264 encoder for Blu-ray, share the bits to fill the disc:
      trellis quantization, B pictures chosen by the motion, frame or field coding for interlaced video, and one pass
      that looks over the whole clip first, as two passes do.
      <br><br>
      In most of the measured cases the disc came nearer the source than ffmpeg at its best settings, at the same bit
      rate. The figures and pictures are in <a href="docs/quality.md">the comparisons</a>.
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/check-en.png" alt="The Build panel set to a Blu-ray folder with 89 MiB of 23 GiB used, and the Check Project window with every item checked and 0 items found" width="100%">
      <br>
      <sub>The Build panel and the project check, with nothing found.</sub>
      <h3>Check, build and write</h3>
      <b>Check Project</b> lists what would go wrong, item by item, in the words Encore used. Then build a
      <code>VIDEO_TS</code> or <code>BDMV</code> folder, an ISO image, a DDP image for pressing, or, on Windows, a disc,
      with the write speed, several copies, erasing a rewritable disc and reading it back.
      <br><br>
      DVD-5 and DVD-9 with the layer break, BD-25, BD-50 and BDXL, a capacity meter, files for a computer beside the
      video, and a label for printable discs as a DesignCraft document.
    </td>
  </tr>
</table>

<br>

## Everything in the box

<table>
  <tr>
    <td width="33%" valign="top">
      <h4>DVD-Video</h4>
      MPEG-2 (720, 704 and 352 wide) and MPEG-1 video, and LPCM (up to 96 kHz, 24-bit), AC-3, DTS and MPEG-1
      Layer II (PAL) sound, put on as they are or re-encoded to MPEG-2 · NTSC and PAL, 4:3 and 16:9 · titles built
      from several clips, chapters, several audio tracks, subtitles with colour sets and colour groups · region codes ·
      playlists and chapter playlists · <code>VIDEO_TS</code> folders, ISO images and DDP images, DVD-9 with its layer
      break
    </td>
    <td width="33%" valign="top">
      <h4>Blu-ray Disc</h4>
      BDMV folders and ISO images · SD video (720×480 and 720×576) as MPEG-2 or, by the disc's codec setting, H.264 ·
      HD video: 1080p 23.976 / 24 and 720p 59.94 / 50 / 23.976 / 24 as H.264, 1080i 59.94 / 50 as MPEG-2 or
      interlaced H.264, with titles, subtitles, menus and pop-ups at the HD size too · sources at 29.97 and 25 fps
      become 1080i 59.94 / 50 at their own speed · H.264 in <code>.m2ts</code>, <code>.mkv</code>, <code>.mp4</code>
      or <code>.mov</code> that fits a Blu-ray, interlaced 1080i too, goes on as it is when its frame rate is exactly
      the disc's (24 fps on a 23.976 disc is converted), read straight from the source file, so no working space the
      size of the video is needed · the Disc panel can stop the build rather than convert a clip that cannot go on as
      it is, or rather than leave off sound that runs past the end of the video · LPCM up to 7.1 and 192 kHz, 24-bit
      (a FLAC soundtrack used whole goes on as LPCM too), AC-3 or DTS · PG subtitles, IG menus (always-on and pop-up,
      motion menus too), user operations (UO masks)
    </td>
    <td width="33%" valign="top">
      <h4>Sources</h4>
      Video: MP4, MOV, MKV, MXF, MPEG program and transport streams, m2v, DV and more · audio: WAV, AC-3, MP3, AAC,
      AIFF, FLAC and more · pictures: PNG, JPEG, PSD, TIFF, HEIC, AVIF, WebP and more, in the colours their profiles
      give, and SVG drawn at the size shown · subtitles: SRT, WebVTT, ASS / SSA, SCC, MCC, EBU STL, TTML, SAMI and
      timecode text, in UTF-8, UTF-16 or Shift_JIS, the picture subtitles of VobSub and Blu-ray <code>.sup</code>
      files, and the DVB subtitles, teletext and ARIB captions inside TV recordings · Craft documents: FilmCraft
      sequences (<code>.fcproj</code>), SoundCraft sessions (<code>.scraft</code>), EffectCraft projects
      (<code>.ecproj</code>) · a video hours long and tens of gigabytes in size can be used right after it is imported
      · <b>Blu-ray to DVD</b>: <b>File ▸ Import ▸ Blu-ray…</b> makes a timeline of an unencrypted Blu-ray's playlist
      (its clips, chapters, LPCM, AC-3 and DTS sound, the Dolby Digital inside Dolby TrueHD, and subtitles) and its
      menu a motion menu with the same buttons linked to the same chapters, ready to build as a DVD
    </td>
  </tr>
  <tr>
    <td width="33%" valign="top">
      <h4>Menus</h4>
      Placing buttons (choose several, align, distribute, arrange, copy and paste) · links with the pick whip ·
      default buttons and auto-activate · backgrounds of a colour, a picture or a video, and menu audio · end action
      and duration · chapter indexes · library presets, chapter templates over several pages too, and library items
      from PSD and picture files or folders · image and shape layers with drop shadow, flip and rotate · guides ·
      vertical text · creating a text subpicture · motion menus · PSD import with buttons found by their layer names,
      and layered PSD export with editable text
    </td>
    <td width="33%" valign="top">
      <h4>Timelines</h4>
      A dropped clip goes after the clips so far, with a chapter at the join · MPEG-2 that goes on as it is is trimmed
      at GOP starts, and sources that need converting and HD are joined at build time and trimmed to the frame ·
      chapter points · audio and subtitle tracks · the timeline's colour set picks the subtitle colours · a subtitle
      clip can be deleted, cut, copied and pasted on its own, as in Encore, and has a text frame of its own · still
      clips · timelines of sound alone · several clips moved, trimmed or deleted together · end actions, each
      chapter's too · remote menu · playback with sound (Space; the speaker in the track header picks the audio track
      the Monitor plays; a video whose picture cannot be decoded still plays its sound, and the Monitor says why) ·
      the Monitor decodes in the background, so the window does not stop while the playhead is dragged
    </td>
    <td width="33%" valign="top">
      <h4>Navigation and preview</h4>
      First play · title button · remote menu · links · Flowchart · playlists and chapter playlists · slideshows with
      Encore's transitions and their options and its sixteen pans with zoom, a slide's name and description as a
      subtitle · Project Preview on DiscCraft's own player: the remote's arrows, title and menu, audio and subtitle,
      chapter, pause; titles play with video and sound and go on into their end action; converted video at the
      disc's quality and interlaced video field by field; full screen on another display · built discs can be played
      in the Monitor too
    </td>
  </tr>
  <tr>
    <td width="33%" valign="top">
      <h4>Converting</h4>
      Sources that do not fit the disc are converted during the build, in <code>&lt;project name&gt;.cache</code>
      beside the project file, so the output holds only the disc (<code>build --cache &lt;folder&gt;</code> keeps
      them in a shared folder) · sound to Dolby Digital (AC-3) at 192 kbit/s stereo, or 448 kbit/s 5.1 for five to
      eight channels · bit rates shared to fit the disc · several sources converted at once (the MPEG-2 encoder works
      on every core, over rows of macroblocks, and AC-3 is encoded in pieces on every core) · <b>Transcode Now</b>
      converts in the background before the build · Encore's quality presets (VBR one-pass and two-pass, CBR) and
      presets of your own, settings for each asset and Revert to Original · 3:2 pulldown for 23.976 sources · on
      Windows, HD H.264 on the graphics card's encoder (Preferences) · open GOPs on DVD · <b>Use Maximum Render
      Quality</b> (Lanczos scaling, and deinterlacing that looks at the frames around) on by default
    </td>
    <td width="33%" valign="top">
      <h4>Output and writing</h4>
      DVD-5 / DVD-9, BD-25 / BD-50, BDXL (100 GB triple layer, 128 GB quad layer) · capacity meter · DVD-ROM and
      BD-ROM content, files for a computer beside the video · folders, ISO images, and DDP images for pressing a DVD ·
      writing to a disc on Windows from the Build panel's <b>DVD Disc</b> and <b>Blu-ray Disc</b> output, with the
      write speed and the number of copies, erasing rewritable discs, and checking the disc by reading it back ·
      <code>recorders</code> and <code>burn</code> on the command line · disc labels for printable discs, made as
      DesignCraft documents, or PSD files for PhotoCraft when DesignCraft is not there
    </td>
    <td width="33%" valign="top">
      <h4>The workspace</h4>
      Encore's arrangement and menu bar: the Project, Menus, Timelines and Build tabs, the Monitor, Menu Viewer and
      Flowchart, the Properties panel, the Layers and Library panels and the Timeline Viewer · tabs dragged to
      reorder, move, split and float, closed with × and opened again from the Window menu · arrangements saved as
      named workspaces · the Project panel's right-click menu laid out as Encore's (rows not made yet are grey) ·
      autosave, and the work recovered after an unexpected end · a project double-clicked goes to the DiscCraft that is
      running · one action undoes in one step · English and Japanese · the interface theme shared with the other
      Craft apps
    </td>
  </tr>
</table>

<br>

## Discs that follow the specifications

DiscCraft writes every part of the disc itself, from the video and sound streams to the navigation and the file
system around them. It is made from the public specifications and published material only, in a clean room: the code
of other disc tools is not read or copied, and other programs are used only from the outside, to check what DiscCraft
wrote.

- **Before the build:** <b>Check Project</b> looks at links, end actions and overrides, the first play and the title
  button, the size of each menu, overlapping buttons, bit rates over the disc's limit, subtitles that run over or
  leave gaps, the disc's capacity, missing media and more, and groups what it finds by item, in the words Encore used.
- **Without building:** the Project Preview plays the project on DiscCraft's own DVD and Blu-ray (HDMV) player.
- **After the build:** <b>Simulate</b> in the Build panel runs that player through every state a built DVD can reach,
  looking for dead ends and loops, and checks the disc's structure; <code>disccraft-cli check-disc</code> does the same
  check of a folder, an ISO image or a DDP image without the project, and lists every broken reference or bound with
  the file and the object in it. For a Blu-ray Disc, <code>--streams</code> also reads the video to its end and checks
  it against what a player's decoder needs.
- **After writing:** the disc is read back and compared with what was written.
- **Where it was checked:** on Windows x64, with ffmpeg and ffprobe, VLC, Windows' own mounting of the ISO images,
  PowerDVD for DVD and Blu-ray ISO images, and DiscCraft's own checks. How the discs play on home players is not
  recorded yet.

<br>

## Built for agents

Every action is a command of one engine: 291 of them, the same from the window, the command line, the JSON control
channel and the MCP server. What works by hand works from a script or an AI agent.

A script is one command a line. This one, `make-film.jsonl`, makes a DVD of `film.mp4` with a menu of one button
(1, 2 and 3 are the ids the commands before gave the video, the timeline and the menu):

```
{"command": "file.new", "params": {"kind": "dvd", "standard": "ntsc"}}
{"command": "asset.import", "params": {"path": "film.mp4"}}
{"command": "timeline.create", "params": {"asset": 1, "name": "Film"}}
{"command": "menu.create", "params": {"name": "Main Menu"}}
{"command": "menu.addButton", "params": {"menu": 3, "label": "Play Film", "target": {"timeline": 2}}}
{"command": "timeline.setEndAction", "params": {"timeline": 2, "target": "lastMenu"}}
{"command": "nav.setFirstPlay", "params": {"target": {"menu": 3}}}
```

```sh
# The project from the script, then the disc
disccraft-cli run film.dcproj make-film.jsonl
disccraft-cli build film.dcproj --iso film.iso

# One command on a project, the answer as JSON
disccraft-cli exec film.dcproj project.check

# The finished disc checked without a player (--streams also reads a Blu-ray Disc's video)
disccraft-cli check-disc film.iso

# Every command, with its parameters
disccraft-cli commands --json

# An MCP server on standard input and output, kept to one folder
disccraft-cli mcp --automation-read-root ./discs --automation-write-root ./discs
```

The MCP server has three tools: <code>disccraft_commands</code> (the command list), <code>disccraft_execute</code>
(run a command) and <code>disccraft_inspect</code> (the project and its check results). It does not start without the
folders its tools may read and write, and refuses files outside them. With <code>--bridge</code> it drives the
DiscCraft window that is open instead (<code>disccraft --control</code>, with a session token), and adds
<code>disccraft_screenshot</code>. The details are in the manual:
[20. Command Line and Scripts](docs/manual/en/20-command-line.md) and
[21. Using DiscCraft from AI Agents](docs/manual/en/21-mcp.md); every command is listed in
[25. Command Reference](docs/manual/en/25-commands.md).

<br>

## Under the hood

- **Engine first:** a project model and a command engine, with a thin egui interface on top. The crates are in layers,
  checked at build time, and nothing below the interface uses the window's libraries.
- **Its own formats:** DiscCraft's own crates write MPEG-2 video, program streams, subpictures, IFO files, MPEG-2
  transport streams, BDMV, PG and IG, UDF and ISO 9660, and DDP, and read DV, FFV1, H.263 and the lossless codecs.
  H.264 and AC-3 come from craft-libs, the Craft apps' shared libraries.
- **No crashes:** no panics outside the tests, numbers from files treated as hostile, and jobs run so that a failure is
  reported, not a crash. <code>unsafe</code> code is allowed in one crate only, for the operating system's interfaces.
- **ffmpeg only in the tests:** the tests use ffmpeg and ffprobe to make material and to check what DiscCraft wrote.
  DiscCraft itself never calls, links or ships them.
- **Tested:** more than 5,300 tests, among them discs built from generated material and checked with outside
  decoders, the player's walk through every state, a sweep through the interface, and every command given hostile
  values.

<details>
<summary>The crates</summary>

```
DiscCraft/
├─ apps/
│  ├─ disccraft/     (the app)
│  └─ disccraft-cli/ (the command line and the MCP server)
├─ crates/
│  ├─ mpeg2venc/     (MPEG-2 video encoder, main profile at main level)
│  ├─ ac3enc/        (Dolby Digital, through craft-audio)
│  ├─ psmux/         (MPEG-2 program streams)
│  ├─ spu/           (DVD subpictures)
│  ├─ ifo/           (DVD navigation files)
│  ├─ m2tsmux/       (MPEG-2 transport streams for Blu-ray)
│  ├─ bdmv/          (Blu-ray navigation files)
│  ├─ pgs/           (Blu-ray PG subtitles and IG menus)
│  ├─ udf/           (UDF 1.02 and 2.50 with ISO 9660, and reading them back)
│  ├─ ddp/           (DDP images)
│  ├─ dv/            (DV)
│  ├─ ffv1/          (FFV1)
│  ├─ h263/          (H.263)
│  ├─ lossless/      (QuickTime Animation, HuffYUV, UT Video)
│  ├─ project/       (the project model)
│  ├─ vm/            (the DVD and HDMV player)
│  ├─ menu/          (drawing menus)
│  ├─ motion/        (EffectCraft integration)
│  ├─ photo/         (PhotoCraft integration: PSD and more)
│  ├─ sound/         (SoundCraft integration)
│  ├─ film/          (FilmCraft integration)
│  ├─ nav/           (navigation)
│  ├─ transcode/     (converting sources)
│  ├─ check/         (the project check)
│  ├─ dvd/           (building DVDs)
│  ├─ bd/            (building Blu-ray Discs)
│  ├─ build/         (the build)
│  ├─ engine/        (the commands)
│  ├─ ui-egui/       (the interface)
│  ├─ automation/    (the control channel)
│  ├─ platform/      (the operating system)
│  └─ test-support/  (for the tests only)
├─ assets/
├─ docs/
└─ xtask/
```

</details>

<br>

## Get started

The easiest way is a package from the [latest release](https://github.com/mOqOm/DiscCraft/releases/latest)
([Downloads](#downloads)). To build it yourself you need Rust 1.95 or newer (rustup):

```sh
git clone https://github.com/mOqOm/DiscCraft
cd DiscCraft
cargo run --release -p disccraft                 # the app
cargo build --release -p disccraft-cli           # the command line, in target/release
cargo xtask test                                 # the tests
```

`cargo xtask ci` runs the whole check a change has to pass: the formatting, clippy, the tests, the crates' layers, the
assets' licences, the line ends, the design system, the manual and the licences of the crates. `cargo xtask` lists its
other tools.

On Linux, playback sound (cpal) needs the ALSA development packages (`libasound2-dev` on Debian and Ubuntu,
`alsa-lib-devel` on Fedora). The tests that compare with ffmpeg are skipped when ffmpeg is not there. Release builds
embed fonts from [craft-fonts](https://github.com/storytold/craft-fonts) (OFL-1.1) for the scripts the interface's own
faces lack, such as Arabic, Thai and Hebrew; point `DISCCRAFT_FONTS_DIR` at a copy of it to have them in your build too,
and without it the system's fonts are used.

Start with [3. Making Your First DVD](docs/manual/en/03-tutorial.md) in the user manual.

> [!IMPORTANT]
> **DiscCraft is an alpha.** It makes DVD-Video and Blu-ray discs with menus today, and here is plainly where it
> stands:
>
> - **Checked on Windows x64 only.** The macOS, Linux and Windows on Arm packages are built and packaged
>   automatically and nothing more: nobody has opened their window or checked a disc they made.
> - **Checked on computers.** Discs are checked with the tools and players named
>   [above](#discs-that-follow-the-specifications). How they play on home players is not recorded yet.
> - **Writing discs on Windows only.** Tried on real drives with DVD-R, DVD-RW, DVD+R DL and BD-RE discs, not yet with
>   other kinds. On macOS and Linux, build a folder or an ISO image and write it with another program.
> - **Not yet:** 4K Ultra HD Blu-ray (3840×2160, HEVC, HDR10, BD-66 and BD-100) is planned. Keeping more of the
>   conversion inside the graphics card is too: today that is H.264 and HEVC in MP4, MOV, MKV and transport streams
>   on an NVIDIA card on Windows, interlaced ones too, not MPEG-2 and not the DVD encoder's motion search.
> - **Not planned:** copy protection (CSS, AACS and the like, which need a licence; only the region code flags can be
>   set), BD-J (Java) menus (Blu-ray menus are HDMV), encoding DTS, Dolby TrueHD or DTS-HD (DTS from a file goes on as
>   it is), and editing video (that is for FilmCraft).
> - **Waiting on others:** interlaced H.264 (MBAFF) comes from DiscCraft's fork of craft-libs' craft-video, sent to
>   craft-libs and waiting to be merged there.
>
> Reports of what works and what does not are welcome in [Issues](https://github.com/mOqOm/DiscCraft/issues). The
> limits are listed in [22. Limits and Rules](docs/manual/en/22-limits.md).

<br>

## Documentation

- [The user manual](docs/manual/en/README.md), in chapters with pictures of the screen ([日本語](docs/manual/ja/README.md)),
  also as a PDF in each release
- [What changed in each version](CHANGELOG.md) ([日本語](CHANGELOG.ja.md))
- [Picture and sound quality](docs/quality.md): DiscCraft's discs against the source and other tools
  ([日本語](docs/quality.ja.md))
- [Keeping more formats on a Blu-ray](docs/bluray-format-qualification.md): a checklist for such changes
  ([日本語](docs/bluray-format-qualification.ja.md))
- Open issues and planned work: [Issues](https://github.com/mOqOm/DiscCraft/issues), in English and Japanese
- [Reporting a security problem](SECURITY.md) ([日本語](SECURITY.ja.md))

Documents for people are in English and Japanese: the file with the bare extension (`docs/quality.md`) is the English
one and the one with `.ja` (`docs/quality.ja.md`) the Japanese, and each links to the other at the top.

<br>

## Downloads

Every [release](https://github.com/mOqOm/DiscCraft/releases) carries packages built on GitHub's runners. The latest is
[here](https://github.com/mOqOm/DiscCraft/releases/latest). Nothing is signed with a developer certificate yet.

### Windows

| Build | Installer | Portable (nothing installed) |
|---|---|---|
| x64 | `disccraft-<ver>-windows-x64.msi` | `disccraft-<ver>-windows-x64-portable.zip` |
| Arm64 | `disccraft-<ver>-windows-arm64.msi` | `disccraft-<ver>-windows-arm64-portable.zip` |

Windows SmartScreen asks before the installer first runs. The programs need nothing that Windows does not have: the
Visual C++ runtime is inside them (0.1.0-alpha.30 and earlier needed Microsoft's Visual C++ Redistributable, and did
not start without it), and Media Foundation, which the hardware encoder is driven through and which an N edition of
Windows has only with its Media Feature Pack, is used only where it is there. `disccraft-cli.exe` is beside
`disccraft.exe` (`C:\Program Files\DiscCraft` when installed).

### macOS (Apple silicon and Intel in one)

| What | File |
|---|---|
| The app (DiscCraft.app) | `disccraft-<ver>-macos-universal.dmg` |
| The command line | `disccraft-cli-<ver>-macos-universal.zip` |

Gatekeeper stops the app the first time: open it from the right-click menu, or remove the mark with
`xattr -d com.apple.quarantine`.

### Linux

| Format | x86_64 | aarch64 | riscv64 |
|---|---|---|---|
| AppImage (with `.zsync` for updates) | `disccraft-<ver>-linux-x86_64.AppImage` | `disccraft-<ver>-linux-aarch64.AppImage` | |
| Flatpak | `disccraft-<ver>-linux-x86_64.flatpak` | `disccraft-<ver>-linux-aarch64.flatpak` | |
| Debian, Ubuntu | `disccraft-<ver>-linux-x86_64.deb` | `disccraft-<ver>-linux-aarch64.deb` | `disccraft-<ver>-linux-riscv64.deb` |
| Fedora, openSUSE | `disccraft-<ver>-linux-x86_64.rpm` | `disccraft-<ver>-linux-aarch64.rpm` | `disccraft-<ver>-linux-riscv64.rpm` |
| Arch | `disccraft-<ver>-linux-x86_64.pkg.tar.zst` | `disccraft-<ver>-linux-aarch64.pkg.tar.zst` | |
| Tarball | `disccraft-<ver>-linux-x86_64.tar.gz` | `disccraft-<ver>-linux-aarch64.tar.gz` | `disccraft-<ver>-linux-riscv64.tar.gz` |

The `.deb`, `.rpm` and Arch packages bring the libraries DiscCraft needs (ALSA, X11, Wayland, EGL) and recommend
Vulkan and a Japanese font. The AppImage and the tarball use the system's, and bring copies of those some desktops do
not have (`libxkbcommon-x11` with what it needs, `libwayland-egl`): when the window does not come up, start DiscCraft
from a terminal, where it names the package that is missing.

The AppImage is there under two names, `disccraft-<ver>-<arch>.AppImage` and the same file with `linux` in its name,
which is the one **Help ▸ Check for Updates…** looks for. It starts the command line with `disccraft-cli` as its
first argument. Every AppImage begins with a small program that is not DiscCraft's, the AppImage runtime, which
mounts the rest. It contains libfuse, changed by the runtime's authors and licensed under the LGPL-2.1:
[NOTICE](NOTICE) has the licences, and each release the source.

### In each release too

| File | What it is |
|---|---|
| `disccraft-<ver>-manual-en.pdf`, `disccraft-<ver>-manual-ja.pdf` | The user manual |
| `disccraft-<ver>-comparisons-en.pdf`, `disccraft-<ver>-comparisons-ja.pdf` | The picture and sound quality comparisons |
| `disccraft-<ver>-appimage-runtime-source.tar.gz` | The source of the AppImages' runtime. Not needed to run DiscCraft |
| `disccraft-symbols-<ver>-<system>.tar.xz` | Symbols of the Linux and macOS programs. Not needed to run DiscCraft: the developers look up crash records in them |
| `SHA256SUMS.txt` | The SHA-256 of every file |

<br>

## DiscCraft and the Craft apps

DiscCraft is a project of its own. It is built on [craft-libs](https://github.com/storytold/craft-libs), the
libraries the Craft apps share, and on crates of [FilmCraft](https://github.com/storytold/filmcraft), and it works
with the files of these apps:

| App | What DiscCraft does with it |
|---|---|
| [FilmCraft](https://github.com/storytold/filmcraft) | Opens a sequence of a `.fcproj` project as a timeline, its markers as chapter points; <b>Edit Original</b> opens a video in it |
| [PhotoCraft](https://github.com/storytold/photocraft) | Menus and pictures from PSD files; <b>Edit Original</b> opens a picture or a menu's PSD in it |
| [SoundCraft](https://github.com/storytold/soundcraft) | A `.scraft` session as a sound asset; <b>Edit Original</b> opens it there |
| [EffectCraft](https://github.com/storytold/effectcraft) | A `.ecproj` composition as a video, and <b>Menu ▸ Create EffectCraft Composition…</b> for a motion menu's background |
| [DesignCraft](https://github.com/storytold/designcraft) | Disc labels for printable discs, as DesignCraft documents |

<details>
<summary>The FilmCraft and craft-libs crates DiscCraft uses</summary>

Crates from FilmCraft (MIT OR Apache-2.0) are used as git dependencies (at a pinned revision), from FilmCraft's own
repository. The crates used are listed in [NOTICE](NOTICE).

| Crate | What it is used for |
|---|---|
| filmcraft-time | exact time with integer ticks |
| filmcraft-geom | coordinates and rectangles |
| filmcraft-color | colour conversion |
| filmcraft-bitstream | reading and writing bits |
| filmcraft-frame | frames |
| filmcraft-media | reading source media |
| filmcraft-codecs | decoding MP4, MOV, MKV, MXF, MPEG-TS, PS and more |
| filmcraft-text | drawing text in menus |
| filmcraft-audio-dsp | measuring and normalizing loudness |
| filmcraft-project, filmcraft-format | reading a FilmCraft project (`.fcproj`): a sequence's markers become chapter points |

FilmCraft's crates build on the craft-libs crates (MIT OR Apache-2.0) for things such as video and audio decoding.
DiscCraft uses these craft-libs crates:

| Crate | What it is used for |
|---|---|
| craft-audio | the AC-3 encoder that turns converted sound into Dolby Digital, and the decoder that reads AIFF, AAC, MPEG audio, AC-3 and FLAC files a block at a time |
| craft-video | the H.264 encoder for Blu-ray video (it used to be FilmCraft's filmcraft-h264enc); in the tests also its MPEG-2 decoder, which checks the MPEG-2 encoder's output |
| craft-media | reading MPEG-2 program and transport streams, Matroska, MP4 and MXF (its DV frames), to take out video and sound that fit the disc without converting them |
| craft-ui | docking panels and workspaces |
| craft-captions | subtitle files in ASS / SSA, SCC, MCC, EBU STL, TTML / DFXP and SAMI |
| craft-mcp-server, craft-mcp | the MCP server of `disccraft-cli mcp`, and the folders its tools may read and write |
| craft-theme-store | the interface theme shared with the other Craft apps |
| craft-sniff | an imported file's kind from its first bytes |
| craft-settings | the settings file, `config.toml` |
| craft-dialogs | the system's file dialogs, which never hold up a frame |
| craft-update | **Help ▸ Check for Updates…**: finding, downloading and installing a newer release |
| craft-color-ui | the colour wells and their colour picker, as the other Craft apps have them |
| craft-automation | the control channel of `disccraft --control` the Craft apps share: the window driven by `disccraft-cli mcp --bridge`, scripts and tests, with clicks and keys |
| craft-ipc | a second launch hands its project to the DiscCraft that is running |
| craft-platform | autosave and recovering unsaved work, the log file and the crash log |
| craft-gpu-yuv | pictures scaled and converted on the graphics card |
| craft-fonts-build | the build embeds craft-fonts' faces, which craft-ui's font stack puts under Encore's |
| craft-psd, craft-media-testkit | in the tests only: writing PSD files, and finding ffmpeg and ffprobe for the tests that compare with them |
| craft-design-lint | in the build tools only: the Craft apps' design-system lint (`cargo xtask design`) |

Release builds embed fonts from [craft-fonts](https://github.com/storytold/craft-fonts) (OFL-1.1) for the scripts the
interface's own faces lack (Arabic, Thai, Hebrew, symbols and others); [NOTICE](NOTICE) lists them with their licence.

The craft-libs crates come from DiscCraft's fork of craft-libs ([mOqOm/craft-libs](https://github.com/mOqOm/craft-libs),
at a pinned revision), which adds work not merged into craft-libs yet, most of it sent there as pull requests:
interlaced, 4:2:2 and 10-bit H.264, H.264 and AC-3 quality, fixes to the media readers, and a fix to the menus by
craft-libs' maintainer (a greyed item's letter does nothing).

</details>

<br>

## License and credits

DiscCraft is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. Unless stated
otherwise, contributions to this repository are offered under the same dual licence.

What others made that is in DiscCraft is credited in [NOTICE](NOTICE). Every download also has
THIRD-PARTY-LICENSES.txt, the licences of all the Rust crates in its programs. The pictures, icons and other assets
are listed with their authors, sources and licences in [ATTRIBUTION.md](ATTRIBUTION.md). The screenshots on this page
are DiscCraft's own ([docs/images](docs/images/LICENSE.txt)); the quality comparison is made from SVT's footage under
CC BY 4.0 ([docs/quality](docs/quality/LICENSE.txt)).

<sub>"DVD" and "Blu-ray Disc" are used only to describe the formats, and no logos are used. Adobe, Encore and
Photoshop are trademarks or registered trademarks of Adobe in the United States and other countries. DiscCraft is not
affiliated with Adobe.</sub>
