# 7. Making Slideshows

[Contents](README.md) · Previous: [6. Making Timelines](06-timelines.md#6-making-timelines) · Next: [8. Playlists and Chapter Playlists](08-playlists.md#8-playlists-and-chapter-playlists)

> **In this chapter**
>
> - Create a slideshow from photos
> - Set slide duration, transitions, and audio

Create an empty slideshow with **File ▸ New ▸ Slideshow** (Ctrl+G), then drag images into the Slideshow Viewer. You can
also create one by selecting multiple images and choosing **File ▸ Import ▸ Slideshow…** (Shift+Ctrl+G) (the name is
taken from the first image, and the slide duration defaults to 6 s).

![Slideshow Viewer](../images/en/slideshows/slideshow.png)

| Setting | Description |
|---|---|
| Slide Duration | Default 6 s. Enter using timecode (00;00;06;00 for NTSC). The Properties panel shows **Slides** (how many) and the **Total duration** |
| Scale | Fit / Crop / No Scaling |
| Transition | None / Cross Dissolve / Dip to Black / Wipe / Gradient Wipe / Clock Wipe / Zoom / Push / Slide / Page Turn / Cross Stretch / Stretch / Stretch In / Stretch Out / Stretch Over / Cube Spin / Tumble Away / Iris Round (the viewer's **Default transition**). Its length (**Transition duration**) is 0.1–10 s (default 2 s). Can be overridden per slide: a slide's transition is the cut out of it to the next slide, so the last slide's is not used |
| Transition options | The rows under the slideshow's transition, and under a slide's own transition, in Properties (those its kind uses). **Direction:** (West to East / East to West / North to South / South to North and the four diagonals: Wipe and Slide go along the diagonals; Push, Cross Stretch, Stretch, Stretch In, Stretch Over and Tumble Away go across on a diagonal; Cube Spin goes across only; Page Turn turns from another corner, and Clock Wipe's hand starts from another point), **Reverse** (played backwards: the slide going out and the one coming in swap places), **Border width:** and **Border color:** (a band along the edge where the slides meet, in pixels of the frame), **Anti-aliasing:** (Off / Low / Medium / High: softens that edge), **Position:** (the point Zoom and Iris Round grow from, in pixels from the frame's top left, also outside the frame). Gradient Wipe uses Reverse only; Page Turn, Cube Spin and Stretch In Direction and Reverse; Zoom and Iris Round Position, the border, Anti-aliasing and Reverse; the others Direction, the border, Anti-aliasing and Reverse; Cross Dissolve, Dip to Black and Stretch Out have none. A slide keeps its options whatever its kind, also when it matches the slideshow's setting (while it does, it plays the slideshow's transition with the slideshow's options). The Project Preview softens the edges as the build does. As in Encore, a border's band is about 1.17 times as thick on a PAL DVD, and a 1080i Blu-ray's transitions and Pan & Zoom are drawn field by field (the band and the soft edges counted in the field's lines). A slide other than the last one with a transition out of it other than None (its own, or the slideshow's where the slide matches the slideshow's setting) has a small half-filled square at the top right of its tile |
| Manual advance | When on, each slide stays up until advanced via the remote control. The same checkbox in the sheet when a slide is selected stops only that slide. The slide waits on its own picture, and the whole transition to the next slide runs after the viewer goes on |
| Pan & Zoom | Turning on **Pan & Zoom** in the slide's Properties makes the picture move slowly while the slide is up. **Pan** says where the view travels over the picture: None / North to South / East to West / South to North / West to East / Northwest to Southeast / Northeast to Southwest / Southeast to Northwest / Southwest to Northeast / North to Center / East to Center / South to Center / West to Center / Northwest to Center / Northeast to Center / Southeast to Center / Southwest to Center. **Zoom**: Zoom In / Zoom Out / None. The picture grows to 1.15 times its size; a pan without a zoom shows it that large all the time, from one edge (or corner) to the other or to the middle. The slideshow's **Random Pan & Zoom** writes a random pan and zoom into every slide, over their own settings (each time it is turned on, new ones; slides added while it is on get one too), and turning it off turns Pan & Zoom off on every slide. A slide whose Pan & Zoom is turned off keeps its **Pan** and **Zoom** (grey in Properties), and plays them when it is turned on again. A slide that pans and zooms has **fx** at the bottom right of its tile |
| Create Subtitle | Turns each slide's name and description into subtitles (**Include:** **Name** and **Description** choose which of them goes in). You can choose Highlight (Group), Stroke, and Align for each slide; colors are determined by the slideshow's Color Set |

A slide with that square, or with Pan & Zoom on, has a line along the foot of its tile's picture, as in Encore (it
marks the parts of the show that take rendering). The line is dashed red while the slideshow is not rendered, and solid
green once **File ▸ Render ▸ Slideshow** or a build has rendered it into the build's cache (the one of the place and
output in the **Build** panel). A change to the slideshow turns it red again (a moment after the change; until then the
tile keeps its color). Screen readers say **Rendered** or **Not rendered** with the tile.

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
same time (a tenth of a second at least), so that the slideshow ends with its audio, and the slides' own durations do not count (drag the circle below the audio list, the pick whip, onto audio in the Project panel to add it). Write the slide's name and description in Properties (if set as subtitles, they also become chapter names on the
disc).
**End Action** and **Override** in Properties are the same as a timeline's
([6.5](06-timelines.md#65-end-action-override-remote-menu)). While a slideshow plays from a DVD, the remote's Menu button
returns to the last menu shown; **Remote Menu** sends it somewhere else. On a Blu-ray, choose a pop-up menu there: it
pops up over the slides ([16.1](16-bluray.md#161-pop-up-menus)). Operations turned off in the disc's
**User Operations** are off in slideshows too, and the slideshow's own **User Operations** add to them.

![Slideshow Properties](../images/en/slideshows/properties-slideshow.png)
