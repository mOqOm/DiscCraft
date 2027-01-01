# 2. Getting Started

[Contents](README.md) · Previous: [1. About DiscCraft](01-about.md#1-about-disccraft) · Next: [3. Making Your First DVD](03-tutorial.md#3-making-your-first-dvd)

> **In this chapter**
>
> - Launch DiscCraft and create a new project
> - Save the project
> - Learn where settings are stored

## 2.1 Welcome Screen

When you launch the application, the welcome screen opens.

![Welcome screen](../images/en/getting-started/welcome.png)

- **Recent Projects**: Files you have opened before (up to 10). Click a row to open it. Right-click and choose **Remove
  from List** to remove it from the list (the file is not deleted). Missing files appear grayed out and cannot be
  opened.
- **New Project**: Opens the New Project dialog
- **Open Project…**: Select a `.dcproj` file
- **Exit**: Quit the application

When DiscCraft ended unexpectedly before and a copy of unsaved work is left, **Recover Unsaved Work** asks about it first
([18.1](18-preferences.md#181-general)). **Recover** opens that project; after **Discard**, or when the question is closed,
the welcome screen opens.

After closing the welcome screen, you can do the same things with **File ▸ New ▸ Project** (Ctrl+N) and **File ▸ Open
Project…** (Ctrl+O).

Opening a `.dcproj` from Explorer or another file manager while DiscCraft runs starts no second DiscCraft: the running
one comes to the front and opens the project (asking first about unsaved changes). A project that is open already stays
as it is.

## 2.2 New Project

The **New Project** dialog has two tabs: **Basic** and **Advanced**.

![New Project dialog (Basic)](../images/en/getting-started/new-project.png)

| Tab | Items |
|---|---|
| Basic | Name, Location, Authoring mode (DVD / Blu-ray), TV standard (NTSC / PAL), Blu-ray video format (Blu-ray only), Transcode settings summary |
| Advanced | Aspect ratio (4:3 / 16:9), Disc capacity (DVD5 / DVD9, BD25 / BD50 / BD100 / BD128) |

- Location starts as the folder of your last project, or your Documents folder (on Linux, the one your desktop names).
- If you leave Location empty, you will be asked for a location when saving.
- If Location is a relative path such as "discs" (one that does not start with a drive or /), that folder is made inside your Documents folder.
- You can change the TV standard later in the disc's properties. Where the clips are cut, where the sounds are, and the
  chapters move to the nearest frame at the same time.
- The default TV standard can be changed in [Preferences](18-preferences.md#18-preferences).
- New Blu-ray projects are HD, as in Encore's New Project dialog: H.264, 1920 x 1080 interlaced (**1920x1080 59.94i**,
  29.97 frames a second, for NTSC; **1920x1080 50i**, 25 frames, for PAL), with the Blu-ray codec **H.264 (every
  format)**. The fields show every picture of video at 25 or 29.97 pictures a second, and film (23.976) by 3:2
  pull-down; for a disc of film alone, **1920x1080 23.976p** keeps its pictures whole. Files that match the format are
  placed on the disc as is; files that do not match are converted (by default, average 12 Mbps for H.264 and 25 Mbps
  for MPEG-2. If there is room on the disc, these are raised to use available space—H.264 up to 25 Mbps, MPEG-2 up to
  32 Mbps—and lowered if they do not fit). If you set the Blu-ray video format to **SD (MPEG-2)**, HD assets are
  downscaled and converted to SD.
- Pressing **OK** creates `<Location>/<Name>.dcproj` immediately and starts editing.

Items that can be changed later: Authoring mode, Blu-ray video format, aspect ratio, and capacity via **File ▸ Project
Settings…**; disc name and capacity via **Disc Info** in the **Build** panel; general disc settings (including Blu-ray
video size SD (MPEG-2) / HD (H.264), and Blu-ray codecs **Automatic (MPEG-2 for SD and 1080i)**, **H.264 (every
format)**, and **MPEG-2 (every format)**) via the **Disc** panel.

A DVD made a Blu-ray in **File ▸ Project Settings…** takes the Blu-ray video format the dialog shows, and its menus
move onto that format's frame once: on an HD one a 4:3 menu sits in the middle of the 16:9 frame, and on **SD (MPEG-2)**
the menus stay as they were, 4:3 and 16:9 alike.

## 2.3 Saving

- Choose **File ▸ Save** (Ctrl+S). The project is also saved first when building.
- Choose **File ▸ Save As…** (Shift+Ctrl+S)
- If you try to close, reopen, or exit the application with unsaved changes, a confirmation dialog appears.

The project (`.dcproj`) is a JSON text file. Assets are not copied; they are referenced by path. If you move assets to
another location, they become "Offline," so use **Replace Asset…** to specify the new location. Show it one file, and it
finds the others that moved with it.

A save writes the project under another name first (`‹name›.tmp‹number›` beside it) and puts it in place when it is
whole, so a save cut short (DiscCraft ended, the power failed) leaves the file saved before as it was; what such a save
left beside the project goes at the next save. When a save cannot be made, the window says why and what to do, and the
changes stay in it ([23.5](23-troubleshooting.md#235-messages)). Two DiscCrafts (windows or `disccraft-cli`) with the
same project open do not see each other's changes. When another program (another DiscCraft, a sync tool, a copy) saved
the project's file after this window opened it or last saved it, a save asks first: **Save As…** (the default) keeps
both, **Replace File** puts the project in this window over that save, whose changes are lost, and **Cancel** saves
nothing (a close, an exit or another project that waited for the save does not happen either). A build that begins
with the save waits on the question too, and begins once the project is saved. A file whose bytes are
as they were and only its time moved (a NAS or a sync tool leaves one so), and one that is gone, are saved without
asking; so is the autosave copy. `disccraft-cli` ends with an error and writes nothing then, unless it is given
`--replace` ([20](20-command-line.md#20-command-line-and-scripts)).

The file also says which version of DiscCraft saved it. An older version opens a project as long as it can keep all
of it. A project that holds something an older version would lose is saved as one for the version that keeps it, and
the older version refuses it instead of losing a part of it. From 0.1.0-alpha.30 on, the message names the version that
saved the project ([23.5](23-troubleshooting.md#235-messages)). This keeps projects whole in 0.1.0-alpha.29 and later.
What needs it now are these projects (they are saved as ones for alpha.30 and later, so alpha.29 does not open them):

- a project in which buttons of a menu made from a PSD were deleted or converted to objects (alpha.29 would show the
  deleted buttons' sets again, and write the converted buttons' sets out as button sets)
- a project in which an End Action or an Override chooses the audio or subtitle to switch to
  ([6.5](06-timelines.md#65-end-action-override-remote-menu); alpha.29 would lose those numbers)
- a project in which a button's Override, the disc's Override, the Title Button, a Remote Menu or an item of a playlist
  chooses the audio or subtitle to switch to ([6.5](06-timelines.md#65-end-action-override-remote-menu); alpha.29 would
  lose those numbers too)
- a project in which the eyes of layers of a menu made from a PSD were changed in the Layers panel
  ([9](09-menus.md#menu-pages); alpha.29 would show the layers as the PSD has them)
- a project in which a link goes to an item of a chapter playlist ([8.2](08-playlists.md#82-chapter-playlist); alpha.29
  would not read the link)
- a project in which an item of a playlist plays from a chapter of a timeline or from an item of a chapter playlist
  ([8.1](08-playlists.md#81-playlist); alpha.29 would not read the item)
- a project with a menu whose **Color Set** is **Custom**, or with a **Menu Default** no menu uses
  ([17.5](17-advanced.md#175-setting-highlight-colors-per-button); alpha.29 would take the menu's own set for its Menu
  Default, and lose the project's)
- a project with a menu made from a PSD whose video was set back to **None**, black in its bottom layer's place
  ([9.5](09-menus.md#95-backgrounds-and-motion-menus); alpha.29 would show the PSD's bottom layer again)
- a project with a menu made from a PSD whose background is a still picture in its bottom layer's place
  ([9.5](09-menus.md#95-backgrounds-and-motion-menus); alpha.29 would show the PSD's own bottom layer)
- a project with a menu whose PSD is fitted into part of the frame, as a PSD imported from 0.1.0-alpha.30 on is when it
  does not fill the frame ([9.1](09-menus.md#91-how-to-create-them); alpha.29 would stretch the PSD over the frame, away
  from its buttons)
- a project with a slide that has a transition of its own, with a transition other than Cross Dissolve, Dip to Black and
  Wipe, or with a transition's options other than Encore's first ones ([7](07-slideshows.md); alpha.29 would not read
  the new transitions, and would lose the slides' own transitions and the options)
- a project with a slide that uses one of the twelve pans added in alpha.30 or keeps its **Pan** and **Zoom** while its
  Pan & Zoom is off, or with **Random Pan & Zoom** on beside a slide whose Pan & Zoom is off ([7](07-slideshows.md);
  alpha.29 would not read the new pans, would lose the kept ones, and would give that slide a random pan and zoom)

Projects with one of the following are saved as ones for 0.1.0-alpha.31 and later, so alpha.30 and alpha.29 do not open
them:

- a subtitle that has a text frame of its own (added in the Monitor or imported from a file,
  [11.2](11-subtitles.md#112-editing)). alpha.30 would set it where a subtitle file's subtitles go
- a chapter with an **End Action:** or an **Override:** ([6.3](06-timelines.md#63-chapter-points)). alpha.30 would play
  the chapter on into the next
- a **Main Timeline:** other than the first timeline ([10.1](10-navigation.md#101-first-play-and-title-button)). alpha.30
  would number a DVD's titles as before
- a video whose quality preset sets its own GOP, Dolby Digital bit rate, minimum bit rate or field order
  ([5.3](05-assets.md#53-about-assets)). alpha.30 would transcode it without them
- a **Timeline Default** color set of other colors ([11.3](11-subtitles.md#113-appearance)). alpha.30 would show the
  subtitles in DiscCraft's colors
- a timeline with a still clip ([6.1](06-timelines.md#61-creation)). alpha.30 would take the picture for a video it cannot
  read
- a timeline with an audio track whose clips were all taken off ([6.2](06-timelines.md#62-multiple-video-clips)). alpha.30
  would take the empty track for one of a sound file that is missing
- a program stream or QuickTime video, imported or put in with **Replace Asset…** in this version, whose sound goes on
  for a second or more after its last picture ([6.1](06-timelines.md#61-creation)). alpha.30 would end its sound, and a
  QuickTime movie's clip, with its pictures
- a timeline that keeps black after its last video clip, or an audio clip that keeps black after its sound, a shorter file
  having been put in its place with **Replace Asset…** ([5.3](05-assets.md#53-about-assets)). alpha.30 would end the title
  or the sound with the file
- a recording, imported or put in with **Replace Asset…** in this version, whose sound moves to another stream on the way
  and is heard as one. alpha.30 would be silent after the move
- a menu on one of the project's named color sets (its **Color Set:** shows the set's name,
  [9.4](09-menus.md#94-colors-and-highlights)). alpha.30 would keep the menu's colors as its own, which the set would no
  longer change
- a timeline or a slideshow on one of the project's named subtitle color sets (its **Color Set:** shows the set's name,
  [11.3](11-subtitles.md#113-appearance)). alpha.30 would keep the colors as its own, which the set would no longer
  change
- a menu made from a PSD whose background picture lies under all its layers
  ([9.5](09-menus.md#95-backgrounds-and-motion-menus)). alpha.30 would show black through the PSD's clear parts
- a button of a PSD converted to an object with its video frame ([9.2](09-menus.md#92-buttons)). alpha.30 would put the
  frame back where the PSD has it, without its picture
- a menu made from a PSD with layers moved, resized, deleted or converted to buttons or replacement layers with the
  **Direct Select Tool** ([9.2](09-menus.md#92-buttons)). alpha.30 would put the layers back
- a menu whose PSD was imported in this version and is drawn larger or smaller to fit the frame, or whose **Automatic**
  color set took the colors of `(=1)`–`(=3)` layers below 100 % opacity ([9.1](09-menus.md#91-how-to-create-them)).
  alpha.30 would draw its pictures a pixel off, and its highlights opaque
- menu text, or a button with text, made in this version ([9.3](09-menus.md#93-text-and-shapes)). alpha.30 would draw the
  text at its old width (1 on 4:3, 3/4 on 16:9)
- a guide above or left of a menu's picture ([9.3](09-menus.md#93-text-and-shapes)). alpha.30 would put it on the
  picture's edge

A project in which the lock of a layer of a menu made from a PSD was changed in the Layers panel
([9](09-menus.md#menu-pages)) is saved as one for 0.1.0-alpha.32 and later, so alpha.31 and earlier do not open it
(alpha.31 does not read the locks, and would let every layer be chosen and moved). A project without such a change is
saved for the versions it was before.

0.1.0-alpha.28 also opens projects saved by alpha.29 and later, but loses these parts of them without a word:

- subtitles that followed a trimmed, cleared or moved video clip ([11](11-subtitles.md)) go back to the file's own
  times, and a subtitle track of a VobSub's second or later language shows the first
- text that goes on in another frame (**Object ▸ Thread Text into New Frame**) falls apart into separate texts
- a slideshow's own **Override**, **Remote Menu** and **User Operations** ([7](07-slideshows.md))
- **Require LPCM for FLAC** ([16](16-bluray.md#require-lpcm-for-flac))
- a layered document (PSD) in the Project panel that is used only as a menu's background leaves the Project panel

Keep a copy of such a project before you open it in alpha.28.

Files that DiscCraft makes for the project go into folders beside it:

| Folder | Contents |
|---|---|
| `<Project>.menus` | PSD files of menus edited in PhotoCraft or similar tools, pictures placed from the Library, EffectCraft projects and movies |
| `<Project>.subtitles` | Subtitles and DTS sound taken out of videos and discs |
| `<Project>.cache` | Converted video and audio ([14.6](14-build.md#146-about-output)). It is only there to save time: what is missing is converted again |

What was made before the first save is kept in `DiscCraft` in the temporary folder, and is put there when you save. The
temporary folder is the user's own `%TEMP%` on Windows. On Linux and macOS it is the system's temporary folder (on Linux
`TMPDIR`, else `/var/tmp`; on macOS that of `TMPDIR`) when that is the user's alone, else a folder of the user's
alone in it, `disccraft-<user number>`, or, when another user has made that one first, `~/.cache/disccraft/temporary`
(in `XDG_CACHE_HOME` when that is set). It is never a folder shared with other users. What a DiscCraft that ended
unexpectedly left there goes at a start a day later or more of a DiscCraft with the same settings folder (`%APPDATA%`
on Windows), but for what an autosaved copy still uses. What a DiscCraft with another settings folder left stays, and
nothing goes while the recovery folder cannot be read (only what is in the user's own folders goes, without following
links). DiscCraft keeps caches there too: `disccraft-sessions` (the
mixdowns and renders of SoundCraft sessions and EffectCraft projects), `disccraft-ts-audio` (sound taken out of
transport streams when no media cache is kept) and `disccraft-cut-index` (where the pictures of video files are, for
their cut points). What has not been changed for a month goes from them at a start (a mixdown, a render or a sound: a
month after it was last used), and so does a part of a render that ended with its DiscCraft, a day later. When you move the project to another folder or another
PC, take `.menus` and `.subtitles` along with it, and the assets too.

DiscCraft names the files it makes after the menu, the layer, the timeline or the disc they are for. A name Windows
takes for a device (`CON`, `PRN`, `AUX`, `NUL`, `COM0`–`COM9`, `LPT0`–`LPT9`, also with an extension: `con.png`) gets
`_` after it (`CON_.png`), the dots and spaces at the end of a name go, and a name longer than a folder keeps is cut.
So are the video a FilmCraft sequence is exported to, the default Location of a build
([14.2](14-build.md#142-destination)) and the names that **Export…**, **Export Subtitles** and **Save Frame as File…**
suggest. Files made before keep their names.

## 2.4 Where Settings Are Stored

Workspace layout, display language, recent projects, and table column widths are saved in a settings file.

| Location | Contents |
|---|---|
| Windows: `%APPDATA%\disccraft\config.toml`<br>Other: `~/.config/disccraft/config.toml` (in `$XDG_CONFIG_HOME/disccraft` where that variable is set) | Workspace, panel layout, display language, recent projects, default TV standard, preferences. An older version's `workspace.json` is moved here the first time DiscCraft starts, and left where it is. Saving cannot leave the file half-written, and the previous contents are kept as a backup; a damaged file is set aside and the defaults are used |
| `library.json` in the same folder | Your own menus, buttons, backgrounds, text items, layer sets, and replacement layers added to the Library. Your own styles added in the Styles panel are in `styles.json`. Both are written in a way that a stop half-way does not damage. A file that cannot be read is not written over as empty: it is moved to `library.unreadable.json` (`styles.unreadable.json`) and kept. Items a newer version of DiscCraft added that this version does not know are kept as they are and written back |
| `Recovery` in the same folder | Autosaved copies of a project with unsaved changes ([18.1](18-preferences.md#181-general)). They go when the project is saved or closed, or when DiscCraft quits; one stays only when DiscCraft ends unexpectedly, and the next start offers to recover it. A copy that cannot be opened is kept in `Unopened` in it, and not offered again |
| `logs` in the same folder | The logs: `disccraft.log` of this run, `disccraft.1.log` / `disccraft.2.log` of the two runs before, and `crash-<day>.log` when DiscCraft ended unexpectedly |
