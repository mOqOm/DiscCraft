# 7. Making Slideshows

[Contents](README.md) · Previous: [6. Making Timelines](06-timelines.md#6-making-timelines) · Next: [8. Playlists and Chapter Playlists](08-playlists.md#8-playlists-and-chapter-playlists)

> **In this chapter**
>
> - Create a slideshow from photos
> - Set slide duration, transitions, and audio

Create a slideshow with **File ▸ New ▸ Slideshow** (Ctrl+G; also **Timeline ▸ New Slideshow** and **New ▸ Slideshow** in
the Project panel's right-click menu). With images selected in the Project panel, as in Encore, they become its slides,
in the order of their names (not the order you selected them in), a sound selected with them becomes its audio (sounds
in the order of their names too), and the slideshow is named after the first image (after the sound when no image is
selected; other kinds selected, such as videos, are left out; **‹name› 2** and so on when a timeline or slideshow has
that name). Names go in Encore's order, which is that of Windows (in English, without regard to case): signs, digits,
Latin letters, Greek, Cyrillic, Armenian and Georgian, kana, Hebrew, Arabic and the other scripts, Hangul, kanji.
Accents count only where the letters are the same (ea, éa, èa, eb), and hyphens and apostrophes only where all else is
the same (ab, a'b, a-b, ab-c). Digits are compared one by one, not as numbers (x10 comes before x2). A voiced kana comes
after its plain one (か, が, き), and a katakana before the hiragana of the same sound when nothing else tells them apart.
With nothing of those selected it is an empty **Untitled Slideshow**, onto which you drag images. Either way it opens in
the Slideshow Viewer, with the Monitor showing it, and the Project panel keeps what you selected; **Edit ▸ Undo** takes
it away in one step. You can also create one from image files by
choosing **File ▸ Import ▸ Slideshow…** (Shift+Ctrl+G) (the slides are in the order of the files' names, the name is
taken from the first image, and the slide duration defaults to 6 s).

![Slideshow Viewer](../images/en/slideshows/slideshow.png)

| Setting | Description |
|---|---|
| Slide Duration | 0.5 s to 1 hour, default 6 s. Enter using timecode (00;00;06;00 for NTSC). As in Encore, a time typed shorter than 0.5 s or longer than 40 minutes is taken as the nearest of those, in whole frames, and what is not a time is let go of (the field shows its time again); the same for a slide's own **Duration**, and for a transition's length, taken as 0.1 to 10 s. The Properties panel shows **Slides** (how many) and the **Total duration** |
| Scale | Fit / Crop / No Scaling |
| Transition | None / Cross Dissolve / Dip to Black / Wipe / Gradient Wipe / Clock Wipe / Zoom / Push / Slide / Page Turn / Cross Stretch / Stretch / Stretch In / Stretch Out / Stretch Over / Cube Spin / Tumble Away / Iris Round (the viewer's **Default transition**). Its length (**Transition duration**) is 0.1–10 s (default 2 s). Can be overridden per slide: a slide's transition is the cut out of it to the next slide, so the last slide's is not used |
| Transition options | The rows under the slideshow's transition, and under a slide's own transition, in Properties (those its kind uses). **Direction:** (West to East / East to West / North to South / South to North and the four diagonals: Wipe and Slide go along the diagonals; Push, Cross Stretch, Stretch, Stretch In, Stretch Over and Tumble Away go across on a diagonal; Cube Spin always turns from west to east, whatever its direction, as in Encore; Page Turn turns from another corner, and Clock Wipe's hand starts from another point), **Reverse** (played backwards: the slide going out and the one coming in swap places), **Border width:** and **Border color:** (a band along the edge where the slides meet, in pixels of the frame), **Anti-aliasing:** (Off / Low / Medium / High: softens that edge), **Position:** (the point Zoom and Iris Round grow from, in pixels from the frame's top left, also outside the frame). Gradient Wipe uses Reverse only; Page Turn, Cube Spin and Stretch In Direction and Reverse; Zoom and Iris Round Position, the border, Anti-aliasing and Reverse; the others Direction, the border, Anti-aliasing and Reverse; Cross Dissolve, Dip to Black and Stretch Out have none. A slide keeps its options whatever its kind, also when it matches the slideshow's setting (while it does, it plays the slideshow's transition with the slideshow's options). The Project Preview softens the edges as the build does. As in Encore, a border's band is as thick as that many pixels are wide on the screen, rounded up to an even number of lines (thicker on PAL than on NTSC; on a 4:3 disc 5 or less stays whole pixels of the frame, also across an upright edge). As in Encore, a Wipe's band across a level or an upright edge moves on in steps of those lines (on an interlaced disc of its field's lines; with Anti-Aliasing too, its sides softened in Encore's steps; no band before the Wipe starts), and across an upright edge the pixels at its two ends are colored in part (a border of 7 is 8.8 pixels wide on a 4:3 NTSC DVD), and an interlaced Blu-ray's (1080i, and SD in H.264 and in MPEG-2) transitions and Pan & Zoom are drawn field by field (the band and the soft edges counted in the field's lines; on an NTSC SD Blu-ray the bottom field first). On a DVD each frame is drawn whole, at one moment, as in an Encore DVD project. On a disc of 24 frames a second a transition's last frame already shows the slide coming in, and a slide's Pan & Zoom ends on its last frame, as in Encore. Soft edges without a border are counted in the frame's pixels across and in its lines down, as Encore's. On a disc of 25 or 50 frames a second (PAL) a slide's Pan & Zoom goes on to the frame after the last one that shows it, as in Encore. On an SD Blu-ray, as on a DVD, the slides lie in the middle 704 pixels of the frame (702 on PAL) at the disc's aspect ratio ([22](22-limits.md#22-limits-and-rules)). A slide other than the last one with a transition out of it other than None (its own, or the slideshow's where the slide matches the slideshow's setting) has a small half-filled square at the top right of its tile |
| Manual advance | When on, each slide stays up until advanced via the remote control. The same checkbox in the sheet when a slide is selected stops only that slide. The slide waits on its own picture, and the whole transition to the next slide runs after the viewer goes on |
| Pan & Zoom | Turning on **Pan & Zoom** in the slide's Properties makes the picture move slowly while the slide is up. **Pan** says where the view travels over the picture: None / North to South / East to West / South to North / West to East / Northwest to Southeast / Northeast to Southwest / Southeast to Northwest / Southwest to Northeast / North to Center / East to Center / South to Center / West to Center / Northwest to Center / Northeast to Center / Southeast to Center / Southwest to Center. **Zoom**: Zoom In / Zoom Out / None. The picture grows to 1.15 times its size; a pan without a zoom shows it that large all the time, from one edge (or corner) to the other or to the middle. The slideshow's **Random Pan & Zoom** writes a random pan and zoom into every slide, over their own settings (each time it is turned on, new ones; slides added while it is on get one too), and turning it off turns Pan & Zoom off on every slide. A slide whose Pan & Zoom is turned off keeps its **Pan** and **Zoom** (grey in Properties), and plays them when it is turned on again. A slide that pans and zooms has **fx** at the bottom right of its tile |
| Create Subtitle | Turns each slide's name and description into subtitles (**Include:** **Name** and **Description** choose which of them goes in). You can choose Highlight (Group), Stroke, and Align for each slide (a new slide's **Vertical Alignment:** is 50 %, the middle, as in Encore; the slides of a project saved by an earlier version keep their place); colors are determined by the slideshow's Color Set |

A slide with that square, or with Pan & Zoom on, has a line along the foot of its tile's picture, as in Encore (it
marks the parts of the show that take rendering). The line is dashed red while the slideshow is not rendered, and solid
green once **File ▸ Render ▸ Slideshow** or a build has rendered it into the build's cache (the one of the place and
output in the **Build** panel). A tile's line stands for the slide's Pan & Zoom and the transitions into and out of it,
and a change to the slideshow turns red again only the tiles of what it changes, as in Encore: a transition the two slides
on its sides, a Pan & Zoom its slide and the one on each side joined to it by a transition (the length of a still slide
none; a moment after the change, until then the tile keeps its color). An H.264 slideshow on a Blu-ray encodes again
only the changed slides' part when it is rendered again. Screen readers say **Rendered** or **Not rendered** with the
tile.

Click a slide to choose it. Ctrl+click adds a slide or takes it away, Shift+click chooses every slide from the first
one chosen to the last (the clicked one among them), **Edit ▸ Select All** (Ctrl+A) chooses them all, and a click off
the tiles chooses none; a click on a chosen slide leaves the others chosen. Reorder slides by dragging them: a line
shows the gap the slide goes to (before or after the tile under the pointer, by the side of it the pointer is on), and
a slide let go below the tiles goes to the end; slides chosen together go along in their order and stay chosen.
Pictures dragged from the Project panel onto the slides go in the same way, at the gap the line shows, as one step of
Undo, and become the chosen slides; rows chosen together go in the order they were chosen, and videos and sounds among
them are left out. A slide's right-click menu works on the chosen slides (on the slide alone when it is not one of
them): **Transition** gives them their own transition, or **Match slideshow setting** (the last slide has none: a
slide's transition is the cut out of it to the next slide); **Copy Attributes** takes one slide's transition (with its options) and Pan & Zoom (with its
values, also when it is off) and **Paste Attributes** gives them to the chosen slides (the last slide stays as it is),
to slides of another slideshow too; **Edit Original** opens one slide's picture in the app that edits it;
**Include Subtitle Clip** and **Manual Advance** turn the slides' **Create Subtitle** and **Manual advance** on (off
when all of them have it on); **Preview from Here** opens the Project Preview at the slide's chapter. What one of them changes is
one step of Undo.
Delete the chosen slides with **Edit ▸ Clear** (Delete) or **Clear** in a slide's right-click menu (one Undo brings
them back). Slides chosen together share one sheet in Properties: a field they differ in is empty or shows the mixed
mark (**Pan:** and **Zoom:** can be set when all of them pan and zoom), and what is set there goes to all of them as
one step of Undo. Each slide is a chapter on the disc. A
DVD title has at most 99 chapters (a Blu-ray title 999), so in a longer slideshow the slides from the 99th on are all in
the last chapter: they play on one after another, with **Manual advance** too, and only the last slide waits.

Adding audio allows you to match the length: with **Fit Slideshow to Audio Duration** on, every slide is shown for the
same time (a tenth of a second at least), so that the slideshow ends with its audio, and the slides' own durations do not count (drag the circle below the audio list, the pick whip, onto audio in the Project panel to add it). With it off, a slideshow whose audio is longer than its slides goes on in black after the last slide to the end of the audio (**Total duration** counts it; with **Manual advance** on the last slide, it ends there). Write the slide's name and description in Properties (**Create Subtitle** shows them as the slide's subtitle).
**End Action** and **Override** in Properties are the same as a timeline's
([6.5](06-timelines.md#65-end-action-override-remote-menu)). While a slideshow plays from a DVD, the remote's Menu button
returns to the last menu shown; **Remote Menu** sends it somewhere else. On a Blu-ray, choose a pop-up menu there: it
pops up over the slides ([16.1](16-bluray.md#161-pop-up-menus)). Operations turned off in the disc's
**User Operations** are off in slideshows too, and the slideshow's own **User Operations** add to them.

The Monitor shows and plays the slideshow of the Slideshow Viewer while that viewer is in front (with the Timeline Viewer in
front, its timeline), as in Encore. The pictures are drawn as the disc's: the slides, their Pan & Zoom, the transitions and
the subtitles **Create Subtitle** makes. **Play** (Space) plays them with the slideshow's audio, and the slide on screen is
chosen in the viewer as it plays. The step buttons go one frame (past the end too, as in Encore; with Alt they do
nothing), **Previous Chapter** and **Next Chapter** go from slide to slide (after the last one, to the first), and the
time can be typed (past the end too). As in Encore, → and Page Down go to the next slide and ← and Page Up to the one
before, End to the last slide and Home to the start, each where the transition into the slide ends and with the slide
chosen in the viewer; from the last slide → goes nowhere, and from the first ← nowhere; past the end they go from the
slide chosen. A click on a slide moves the playhead to where the transition into it ends (and a playback goes on from
there). Deleting a slide while the show
plays stops it, and the next slide is chosen and shown. A slideshow with audio and no slides plays the audio over black, and so does its title on the disc, its audio files one
after another, as Encore's DVD does (Encore's Blu-ray build stops on it). A
slide that waits for the remote (**Manual advance**) does not wait
here: use the Project Preview to try it. When the computer cannot draw every frame in time, pictures are left out and the
sound goes on.

![Slideshow Properties](../images/en/slideshows/properties-slideshow.png)
