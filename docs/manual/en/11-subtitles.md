# 11. Subtitles

[Contents](README.md) · Previous: [10. Building the Navigation](10-navigation.md#10-building-the-navigation) · Next: [12. Checking the Project](12-check.md#12-checking-the-project)

> **In this chapter**
>
> - Import subtitle files
> - Edit subtitles and set their colors and positions

## 11.1 Import

- Choose **Timeline ▸ Import Subtitles ▸ Text Script…** (SRT / WebVTT / text with timecodes; UTF-8 / UTF-16 / Shift_JIS;
  ASS / SSA, SCC, MCC, EBU STL, TTML / DFXP and SAMI files can be chosen too) to add a subtitle track to the selected timeline,
  or the file's subtitles to one of its subtitle tracks.
  In an SRT file, text after an empty line inside a subtitle, and a block whose timing line is missing, are read as the
  rest of the subtitle before them, as other players read them. Text in an older encoding of another language
  (Windows-1252, Windows-1251, GBK, Big5, EUC-KR and so on) is recognized.
- The track's language is the one at the end of the file's name (`movie.en.srt`, `movie.pt-BR.srt`,
  `movie.en.forced.srt`, or a three-letter code: `movie.jpn.sup`, `movie.ger.srt`), else the subtitle language of the
  preferences ([18.3](18-preferences.md#183-timeline)), the disc's or the interface's. It can be chosen before the track
  is added. The command line's and MCP's `timeline.addSubtitleTrack` takes the language at the end of the name too, when
  it is given none ([25](25-commands.md#25-command-reference)).
- A file that cannot be read as subtitles (the status bar says why), that holds none, or that is no subtitle file adds no
  track and is not imported: the Project panel and Undo stay as they were ([23.5](23-troubleshooting.md#235-messages)).
- In a text script, a line before the first subtitle that is none (it has no timecodes) and a subtitle with no text are
  left out, and the dialog says so (**‹n› lines are not subtitles, such as line ‹number›: “‹line›”**, **‹n› subtitles
  have no text, such as line ‹number›: “‹line›”** and **OK leaves them out.**; a longer line by its first 80
  characters), where Encore asks to skip each of them.
  A script of such lines only holds no subtitles. The lines below a subtitle are its text, those below one with no
  text on its own line too (Encore asks to skip that subtitle, and then each line below it). The command line's and
  MCP's commands leave them out the same way ([25](25-commands.md#25-command-reference)).
- Formatting inside the file is left out (italics, colors, the tags of WebVTT), except for a subtitle's place: `{\an1}`
  to `{\an9}` in an SRT file (`{\an8}` puts it at the top of the picture), the alignment of ASS / SSA, and `line:`,
  `position:` and `align:` in WebVTT. It becomes the nearest place that a DiscCraft subtitle can have.
- The other subtitles come as Encore's import first places them: left aligned in a text frame over the title-safe area
  (10 % in from each side of the picture), at its bottom ([11.2](#112-editing)). The project keeps them so (the file is
  left as it is), and when another track already shows the same file, the new track gets a copy of its own, so that the
  other track's subtitles stay as they were. Subtitles already in a project do not change.
- The dialog that opens is laid out as Encore's import dialog. **Track:** is **New** or the number of a subtitle track the
  timeline has: at first the last of them, and **New** when there is none. **Text Frame:** is the frame of the subtitles
  that have no place of their own in the file, in pixels of the title's picture (**Left:** 72, **Right:** 648, **Top:**
  48 and **Bottom:** 432 on an NTSC DVD). **Justify:** is their side (**Left**, **Center** or **Right**), and **Vertical
  Alignment:** their place in the frame from its top (100 % is its bottom). The next import starts with the **Justify:**
  and **Vertical Alignment:** given last (until DiscCraft is closed) and with the frame over the title-safe area again, as
  in Encore. **Language:** is for a new track; a track that is there keeps its own. While the frame is less than 2 % of
  the picture wide or high, **OK** is greyed out and **The text frame must be at least 2 % of the picture wide and
  high.** shows.
- Subtitles imported into a track that is there go on it at their times, as in Encore: each subtitle of the track that
  overlaps one of them is taken off whole, and the others stay (ends that only touch do not overlap). As that is what
  happens by default on a timeline with subtitle tracks, the dialog says beforehand how many subtitles go (**‹n›
  subtitles of this track will be replaced**; nothing when none does), and the status bar says it afterwards (**Added
  ‹n› subtitles to the track and took off the ‹removed› they overlapped**, or **Added ‹n› subtitles to the track**).
  One **Edit ▸ Undo** puts the track back as it was, the subtitles taken off with it. Choose **New** in **Track:** to
  add a track instead. From the command line and MCP, `timeline.addSubtitleTrack` always adds a track, and
  `subtitle.importToTrack` imports into the track it names in the same way
  ([25](25-commands.md#25-command-reference)).
- An `.idx` (VobSub) with several languages becomes a subtitle track for each of them.
- You can import subtitles from images (JPG, GIF, PNG, TIF, BMP) using **Timeline ▸ Import Subtitles ▸ FAB Image Script…
  / Image Script…**.

  > **Details**
  >
  > - A FAB Image Script has one image per line (`File Start End Left Top Right Bottom`) and asks for the folder of the
  >   pictures.
  > - An Image Script uses `Display_Area (Left Top Right Bottom)` and `Directory <Folder>`, followed by lines of
  >   `Number Start End File`.
  > - Click the first image with **Map Colors** to choose the colors for **Background** (transparent), **Fill / Color
  >   1** (drawn with the group's fill), and **Outline / Color 2** (the group's stroke).
  > - As in Encore, the colors start as white (background), red (fill) and black (outline). After **OK**, the next import
  >   starts with the colors you chose, until you close DiscCraft (**Cancel** keeps the colors from before).
  > - Any other color takes the nearest of the three and pure blue (0, 0, 255), and a color nearest the blue is drawn in
  >   the group's anti-alias color (both as in Encore; when blue is one of the three, it is that one), so images with
  >   three distinct colors and sharp edges look best.
  > - Each image is stretched or shrunk to fill its place, as in Encore: the line's box in a FAB Image Script, the
  >   `Display_Area` in an Image Script (without one, an image keeps its own size from the top left corner of the
  >   picture).
  > - Lines whose image is not found, and lines that start before the line before them ends, are counted in **Map
  >   Colors**, and **OK** imports the script without them (Encore asks to skip each of them).
  > - Selecting **Relative** shifts only the timecodes of all subtitles by a specified amount (use `-` at the beginning
  >   to shift earlier).
  > - Image subtitles appear in the timeline by their file names, and the text cannot be edited. In Properties, as in
  >   Encore, **Text:** shows the file name, and **Stroke:** (**Unknown**) and **Vertical Alignment:** (**None**) are
  >   greyed out.
  > - An image whose every color is nearest the background color shows nothing, and the build goes on (Encore imports
  >   such an image without a word).
  > - Moving and trimming work the same as for other subtitles.
- Import a subtitle file as an asset, then drag it into the Timeline Viewer to create clips (they come in the same place
  as through **Import Subtitles**).
- **Subtitles in the Video** (MKV subtitle tracks, MP4 / MOV text subtitles and VobSub, the DVB subtitles and teletext of a
  European TV recording, the captions of a Japanese one, the PGS of a clip copied out of a Blu-ray): When you create a
  timeline from such a video, the internal subtitles become subtitle tracks (up to 32). Those DiscCraft cannot read
  (WebVTT and TTML in an MP4, closed captions in a MOV, teletext in Arabic or Hebrew) are left out, and the status bar
  names them.

  > **Details**
  >
  > - Text subtitles (SRT, ASS / SSA, MP4 / MOV text (tx3g)) are extracted as `.srt`, WebVTT as `.vtt`, Blu-ray PGS as `.sup`,
  >   and DVD subtitles (VobSub) as `.idx` and `.sub`. DVB subtitles are pictures too, and are extracted as `.sup`, with
  >   the colors, the transparency, and the places they have on television. They are placed in the `<Project Name>.subtitles` folder next to
  >   the project (or a temporary folder if the project is not yet saved; saving moves them next to it), becoming regular
  >   subtitle assets that can be edited.
  > - The captions of a Japanese TV recording (ARIB captions; South American broadcasts have the same) are text, extracted
  >   as `.srt`. Those at the top or in the middle of the screen stay there; the colors and the readings (furigana) over
  >   kanji are left out. Broadcasters send some characters, such as rare kanji and signs, as drawings, which do not say
  >   what they are: 〓 stands for each, and the status bar says how many there are.
  >   DVB subtitles and Japanese captions are read in an MKV that a recording was put into, too.
  > - Teletext subtitles are text too, extracted as `.srt`: one track for each subtitle page, also those for the hard of
  >   hearing. The colors of their letters other than white are written into the `.srt` (`<font color="…">`, the
  >   colors of teletext) for other programs: DiscCraft leaves them out, as it does any SRT file's. Some programs do not
  >   say which pages are subtitles: DiscCraft then looks for pages that are sent as subtitles in parts of the
  >   recording.
  > - A clip copied out of a Blu-ray (`.m2ts`) does not say which languages its subtitles are in. One still in its disc's
  >   folder (`BDMV/STREAM`) takes them from the disc's clip information (`BDMV/CLIPINF`); for a copy elsewhere, choose
  >   them on the tracks. **File ▸ Import ▸ Blu-ray…** with the whole disc knows them.
  > - ASS decorations (color specifications, shapes) are removed, leaving the text and its nearest place.
  > - The language is taken from what is written in the file.
  > - A VobSub without a palette (such as an MKV made from a VOB alone) is extracted with a default palette that
  >   shows white letters with a black edge.
  > - In a Blu-ray project, each VobSub picture becomes a PGS subtitle (its colors and transparency as they are, and
  >   changing while it is shown if they do on the DVD, as in a fade; enlarged to the Blu-ray's frame).
  > - In a DVD project, PGS pictures are turned into the DVD's four subtitle colors (transparent and three colors
  >   chosen from the whole track). White letters with a black edge become white, black and the gray between.
  > - Forced subtitles (shown even with subtitles turned off, such as translations of foreign-language lines) stay
  >   forced either way.
  > - To add them later, choose **Timeline ▸ Import Subtitles ▸ Subtitles in the Video** (a DiscCraft-only item).
  >   Choose it also after adding more clips to the timeline: the subtitles inside every clip are taken. Those of the
  >   same language and kind go on one track, and a track the timeline already has from one of the clips is extended.
  >   Subtitles that are all there are not added twice, unless you have edited them: then the video's own are added
  >   beside yours.
  > - When the video has been exported again with other subtitles, choose the same item: the new ones take the place of
  >   the old ones on their track. Those you have edited stay, and the new ones are added beside them.
- A `.sup` (Blu-ray PGS) or `.idx` + `.sub` (VobSub) file made for another frame size, such as a 1920 x 1080 disc's
  subtitles on a 720p title or a PAL disc's on an NTSC one, is scaled to the title's.
- The pictures of a `.sup` or VobSub track go on the disc as they are, and the track shows no clips: they move, are
  trimmed and are taken off with the video clips (see below). What needs their text, or changes one subtitle, is not
  offered for such a track: **Timeline ▸ Export Subtitles ▸** greys it out; the Monitor's **Add Subtitle**, **Trim
  Subtitle In Point to Here**, **Trim Subtitle Out Point to Here**, **Previous Subtitle** and **Next Subtitle** are
  greyed out while it is the track shown; a copied subtitle clip is not pasted onto it; and **Track:** of the text
  script import does not offer it.
- Subtitles of one track that are shown at the same time go on the disc together: the later one is placed clear of the
  one already there (above it in the lower half of the picture, below it in the upper half). When they overlap by less
  than 0.4 seconds, the earlier one ends where the later one starts.
- Subtitles shown past the end of the video make the timeline, and the title on the disc, go on in black to their end,
  as in Encore ([6](06-timelines.md)): those of text, and the pictures of a VobSub or PGS file (by their times in the
  file; a last picture that nothing takes off the screen does not count).
- Subtitles follow the video clips: trimming the start of a clip, clearing, ripple deleting or moving it changes the
  subtitles of every subtitle track with it, as it does linked audio. The subtitle file itself is not changed, so trimming the
  clip back brings the subtitles back.

  > **Details**
  >
  > - A subtitle that was already on the screen at the new start of the clip is shown from the start for the time it has
  >   left; subtitles wholly inside a removed part are not shown.
  > - A VobSub picture whose colors or transparency change while it is shown (it fades in or out, or its words light up in
  >   turn) keeps those changes at their times where a trim takes its start or its end, and when it is scaled to a DVD of
  >   the other frame size: from the trim on it shows what it showed there.
  > - A file made for the trimmed video counts its times from the video's new start, and those of a newly added file count
  >   from the start of the timeline: trimming the start leaves a gap before the clip, so move the clip to the start of the
  >   timeline first, then import the file. If it was added before, delete its track and drag the file into the timeline
  >   again.
  > - An exported subtitle track has the times of the timeline. An SRT also has the places: `{\an8}` in front of a
  >   subtitle at the top.
- You can also read text scripts exported by Encore (UTF-16 LE). You can export as SRT / Text Script using **Timeline ▸
  Export Subtitles ▸ Subtitle Track**.
- You can also create subtitles from slide names and descriptions using **Create Subtitle** in **File ▸ New ▸
  Slideshow**.

## 11.2 Editing

In the subtitle track of the Timeline Viewer, drag the ends of clips to trim them. Double-click a clip to take the
playhead to its start, so that the Monitor shows it, and double-click the subtitle on the Monitor to edit the text
(Enter / Shift+Enter for a new line, Esc to confirm). The minimum trim length is 0.4 seconds (13 frames for NTSC, 11
frames for PAL). The Monitor and the Project Preview draw a subtitle as the disc draws it, for the frame of its title: on a
Blu-ray, the frame of the title's format (1280 x 720 for a 720p title, 720 x 480 or 720 x 576 for an SD one, on a 1080 disc
too: [The format of each title](16-bluray.md#the-format-of-each-title)), else the TV standard's SD frame.

![Subtitles on the Monitor](../images/en/timelines/monitor.png)

You can also create them using the subtitle buttons on the Monitor (**Previous Subtitle / Next Subtitle / Trim Subtitle
In Point to Here / Trim Subtitle Out Point to Here / Add Subtitle**). **Add Subtitle** places a clip of the default 2
seconds at the playhead position (it cannot be placed if there is less than 2 seconds until the next subtitle).
**Previous Subtitle** and **Next Subtitle** take the playhead to the start of the subtitle before or after and select
its clip, so that Properties shows it, as in Encore. While you type a subtitle, the five buttons are greyed out, and its
clip in the timeline shows the text as you type, its lines one after another (Ctrl+Z takes back the whole text once
you have finished typing).

As in Encore, each subtitle has a text frame of its own, shown on the Monitor as a box with eight handles. You type
a subtitle in its frame, and its lines stand on the frame's bottom and stack up from there. A subtitle made with **Add
Subtitle** is left aligned in a frame over the title-safe area (10 % to 90 % of the picture each way), as Encore adds
one, and so are the subtitles imported from a file ([11.1](#111-import)), except those with a place of their own in the
file. Those of a project from an earlier version keep their place: centred, unless they have a side of their own, in the
area they had (the title-safe width, a little lower than the title-safe area). When a subtitle clip is selected and the Monitor shows it, its frame shows; it stays selected after you finish
typing. Drag inside the frame to move it, or drag a handle (**Resize the subtitle's frame**) to move that edge or corner;
the frame stays inside the picture. The tip says **Drag to move the subtitle's frame. Double-click to change its text**.
The new place is that subtitle's alone, its lines are broken to the frame's width, and Ctrl+Z puts the frame back. A
project with a subtitle that has a frame of its own is opened only by 0.1.0-alpha.31 and later
([2.3](02-getting-started.md#23-saving)).

In the timeline, dragging a subtitle clip moves it along the track, and dragging the left or right end trims it.
Movement occurs in frame units, stopping at the beginning of adjacent clips, and clips cannot become shorter than 13
frames (clips originally shorter remain their length). The destination is shown with an outline, and Ctrl+Z undoes the
move. Setting **Snap subtitle clips:** to **Enabled** (Preferences ▸ Timelines; default is **Disabled**) makes a moved
clip snap to the clips before and after it on its track, as in Encore: its start to the end of the one before, its end to
the start of the one after (trimming does not snap). When pressing on a chapter point line, the chapter moves as before.

Click a subtitle clip to select it (a white border), and press **Edit ▸ Clear** (Delete) to remove it, as in Encore; you
can also right-click a clip and choose **Clear**. Ctrl+Z brings it back. The track stays when its last
clip goes. The subtitle is taken out of the track's subtitles in the project (the file itself is not changed).

As in Encore, each subtitle track is its own: an edit on one track never changes another. When another track shows the
same subtitle file (a duplicated timeline's track, for instance), the track you edit first gets a copy of the file's
subtitles of its own. The copy appears in the Project panel with a number after the name (**English 2** for **English**), in the folder of
the original, and the other track keeps the subtitles it had. This goes for every edit of a subtitle clip: moving and
trimming it, its text and look, the Monitor's subtitle buttons and the **Edit** commands below. The same Ctrl+Z that
takes back the edit takes back the copy. The copy is saved with the project, goes on the disc for its track, and is
found along with the original when you point the original at the moved file (**Replace Asset…** or **Locate
Asset…**).

The other **Edit** commands work on the selected subtitle clip as well (each is undone with one Ctrl+Z; Encore greys out
Cut, Copy and Paste for a subtitle clip):

- **Copy** (Ctrl+C) keeps the clip: its text, length, look (**Highlight**, **Stroke**, the place and the side) and
  picture. **Cut** (Ctrl+X) also removes it, as Clear does. What you copied last is what Paste makes.
- **Paste** (Ctrl+V) puts a copy at the playhead (on its frame), where **Add Subtitle** would put a new one: on the
  track of the selected subtitle clip, else on the track it was copied from, else on the track shown in the Monitor.
  Subtitle clips never overlap, so a copy that would start inside a clip or run into the next one is not placed (the
  status bar says **The copied subtitle clip does not fit at the playhead**).
- **Duplicate** (Ctrl+D) in the Timeline Viewer copies the subtitle track shown in the Monitor (else the first),
  whichever clip is selected, as Encore's Duplicate Track does: the copy, with the same clips and language, goes below
  the last subtitle track and is shown in the Monitor. With the timeline selected in the Project panel, Duplicate copies
  the timeline.
- **Ripple Delete** (Shift+Delete) removes the clip and moves the subtitle clips after it on its track up by its length.
  The video, the chapters and the other tracks stay where they are.

The pasted clip becomes the selected one.

A subtitle clip's right-click menu is Encore's: **Cut**, **Copy**, **Paste**, **Clear**, **Ripple Delete**, **Update
Markers from Source (Replace All Markers)** (greyed out), **Add Subtitle Track…**, **Delete Subtitle Track**, **Import
Subtitles ▸**, **Export Subtitles ▸** and **Fix Gaps**. Cut, Copy, Clear and Ripple Delete act on the clip under the
pointer, Paste puts the copy on that clip's track at the playhead, and the track and import / export items do what the
Timeline menu's do. With several clips chosen, the right-click of one of them acts on them all
([6.2](06-timelines.md#62-multiple-video-clips)), and on a subtitle clip the track's items follow. Right-clicking a
subtitle track where it has no clip opens Encore's menu of the track: **Paste**, the track items and **Fix Gaps**. The
timeline's own items (**Add Chapter Point Here** and the rest) are in the right-click menu of the rest of the timeline.

**Fix Gaps** is for a Blu-ray title whose frame is not 720x480 (an HD title, or PAL), which needs 5 frames between two
subtitles of a track, as in Encore. There the heading of a track with subtitles closer than that shows a warning
(**Clips don't have safe gaps for BD export.** when you point at it) and the clips' edges at each such gap are marked
in red (while the title's video file is still being read, just after the project is opened, by the disc's format, and
by the title's own once the file is read). **Fix Gaps** (in the right-click of a subtitle clip, of the track where it
has no clip, and of its heading) is
greyed out until a gap of its track is less than 5 frames. It widens every such gap of the track, whichever clips are
chosen, as Encore CS6 does: of the frames a gap lacks, the subtitle before ends half sooner (rounded down) and the one
after starts the rest later; a subtitle that would be shorter than 12 frames stays as it is, and so does its side of
the gap (subtitles that overlap are moved apart the same way). A message then says **Subtitle gaps were successfully
fixed.**, or, when a gap is still less, **Some gaps could not be fixed automatically. Those clips are of the minimum
allowed duration. Fix them manually.** One **Edit ▸ Undo** takes it all back. The subtitle file is not changed: the
track's subtitles become the project's own. A DVD's titles and a 720x480 Blu-ray's need no gap: there is no warning
and Fix Gaps is grey. A Blu-ray Disc that DiscCraft builds with closer subtitles still plays them (each is taken off
in time for the next); Encore stops such a build.

![An HD Blu-ray title's subtitle track with gaps under 5 frames: the warning on its heading, the red clip edges and Fix Gaps in the right-click menu](../images/en/subtitles/fix-gaps.png)

## 11.3 Appearance

When you select a subtitle clip, the **Subtitle Clip** sheet appears in Properties.

| Item | Description |
|---|---|
| Text / Duration / In Point / Out Point | Characters and times. A **Duration** typed makes the clip that long from where it starts (12 frames at least, at 29.97), and an **Out point** ends it there, both up to the start of the next clip on the track; an **In point** moves it there, or, where it would overlap another clip, to the nearest place that holds it (past other clips too), as in Encore. With several subtitle clips chosen, a **Duration** goes to each, and an **In point** puts them one after another from there, each as long as it is, in the same way; the **Out point** is set for one alone. Clips chosen on several tracks all move, or none of them where one cannot. One **Edit ▸ Undo** takes it back (**Change Subtitle Times**) |
| Highlight | Groups 1–3 (color sets). Selecting **Track Setting** follows the track's group |
| Stroke | None / Thin / Medium / Thick / Extra Thick |
| Vertical Alignment | Vertical position in the subtitle's frame (100 % is bottom) |
| Justify | Left / Center / Right (a subtitle added in the Monitor or imported from a file starts at Left, as in Encore, unless the file gives it a place of its own; those of earlier versions at Center. Left and Right align to the edges of the subtitle's frame, the title safe edges for one without a frame of its own) |

Colors are determined by the **Color Set** in the Properties of the timeline (or slideshow for slide subtitles).
**Timeline ▸ Edit Timeline Color Set…** opens that of the timeline open in the viewer.

- The stroke is as wide beside the letters on a Blu-ray disc as on a DVD.
- Each of Groups 1–3 has fill, stroke, and anti-alias colors, each with its opacity (the default colors at first).
- **Timeline Default** is one color set for the whole project, as in Encore: change the colors while it is chosen, and
  every timeline and slideshow on it shows the new colors. Those with colors of their own (**Custom** or a named set)
  keep them.
- The box before each group's anti-alias color is **Create anti-alias color from fill and stroke** (its tip): enabled,
  the group's anti-aliasing (the blending color at character edges) is intermediate between the fill and stroke.
  Disabling it allows you to set it manually. Each group has its own box, as in Encore (the default colors have all
  three enabled).
- **New…** saves the current colors as a project Color Set, which the timeline or slideshow then uses. As in Encore,
  the **New Color Set** dialog asks for its name (**New color set name:**, at first **Copy of** the set shown, such as
  **Copy of Timeline Default**); **OK** is grey while the name is empty, and a name that a set in the list has already
  (**Timeline Default** too; capital and small letters count as different) shows **The color set name you have entered
  is already in use.**, whose **OK** brings the dialog back. Names are up to 64 characters, and each set made is one step
  of **Edit ▸ Undo**. Saved sets can be chosen in the **Color Set** list of every timeline and slideshow, and are shared, as in
  Encore: change the colors of one on a named set, and every timeline and slideshow on that set changes. **Delete**
  deletes the set chosen and puts every timeline and slideshow on it on **Timeline Default**. It asks first, as a menu's
  does: **Yes** to **Delete the color set “‹name›”?** deletes it. In a project from an earlier version, a timeline or
  slideshow that took a named set's colors keeps them as **Custom**.
- **Export…** writes the colors to an Encore color set file (**Color Set Files**, `.cs`, the same kind as a menu's), with
  the name of the set chosen, which Encore reads too; **Import…** reads one (or DiscCraft's own `.dccolors` from earlier
  versions) and, as in Encore, adds it to the project's sets under the file's name, and the timeline or slideshow takes
  it. When a set has that name already (or it is **Timeline Default**), it takes the colors, and **New Color Set** says **Color set name “‹name›” is
  already used. Assign a new name for the imported color set.** above the name, at first **Copy of ‹name›**: click
  **OK** to keep the set.
  Opacities go to the file in Encore's 16 steps, so colors read back have the nearest of them. Use **Reset to Default**
  to put the timeline or slideshow back on **Timeline Default**.

The Monitor and the preview show subtitles as the disc does: the same letters, outlines and places, and for `.sup` and
VobSub tracks the same pictures (on a DVD in its four colors). The first time a long one is shown, it appears after a
moment, once its file has been read.
A line wider than its subtitle's text frame (the title safe area unless the frame was changed: [11.2](#112-editing)) is
broken into several.
Characters that the subtitles' font does not have, such as Korean, Arabic or Thai letters and pictographs, are drawn in
a font of this computer that has them; only characters that none of its usual fonts has become boxes, and the
[Project Check](12-check.md#12-checking-the-project) names those.

A DVD title has 16 colors for all its subtitles. Text takes one black and three for each group in use; `.sup` and VobSub
tracks share the rest, and when they have more colors than that, some are shown in the nearest of the sixteen.

Subtitle text must fit within its text frame, which starts as the title safe area (80 % of the frame). You can check the range with **View ▸ Show Safe
Areas** (Ctrl+6). Subtitles that do not fit are reported in [Project Check](12-check.md#12-checking-the-project).
