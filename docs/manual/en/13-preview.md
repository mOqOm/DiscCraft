# 13. Previewing

[Contents](README.md) · Previous: [12. Checking the Project](12-check.md#12-checking-the-project) · Next: [14. Building](14-build.md#14-building)

> **In this chapter**
>
> - Try the disc without building it (Project Preview)
> - Play and check the built disc (Monitor)

## 13.1 Project Preview (Preview Without Building)

Choose **File ▸ Preview** (Alt+Ctrl+Space), or click the play button in the Tools panel. This opens a window that plays your
current project using the built-in VM, without building it. Playback starts from First Play. If you choose **Preview
from Here** from the right-click menu on a menu or timeline, playback starts from there. You can also test menus with
overlapping buttons (a DVD is not built until the overlaps are fixed).
The preview shows the disc as it will be built. What is left off the disc ([Chapter 12](12-check.md#12-checking-the-project))
is not in it either: the status bar names it when the preview opens (**Left off the disc, as nothing leads there and it
would stop the build: ‹names›**), and so does the box with the current item when the pointer is over it. A menu that is
left off can still be looked at with **Preview from Here**.
The window's size follows the disc's picture and the magnification; it cannot be resized or maximized by hand. At 100%
the picture is 480 lines high for a DVD (576 for PAL) in its 4:3 or 16:9 shape, and 1920 × 1080 for an HD Blu-ray; the
window holds it exactly. When that does not
fit the display, it shrinks until it does.

![Project Preview showing a menu](../images/en/preview/preview-menu.png)

The control bar at the bottom contains the following items, from left to right.

| Part | Content |
|---|---|
| Where it is shown | Click the screen icon to choose **In This Window** or **Full Screen on Display n**. Full screen, the disc's picture fills the chosen display (keeping its shape), and this window shrinks to the control bar and stays above it. On the same display the bar hides after 3 seconds without the mouse or a key, so that the whole picture is seen, and comes back when you move the mouse or press a key (it stays while the pointer is on it or one of its lists is open). On the full-screen side the arrow keys and Enter are the directional pad and Enter too, and Esc brings the picture back into this window |
| Magnification | Below the screen icons. **100%** (to start with) or **50%**. Choosing one resizes the window |
| Audio / Subtitles | Next to the speaker and subtitle icons, select the track to play (only while playing a title) |
| Current Item | Three lines. For a menu: Menu Name / Selected Button / Still or Motion (**Motion (not rendered)** while it stands still, **Rendering ‹n›%** while it is rendered). For a title: Title Name / Chapter / Playback Time |
| Title / Menu | The T button is the remote control's Title Button. The list button is the Menu button (on Blu-ray, the Pop-up Menu appears below it; [16.1](16-bluray.md#161-pop-up-menus)). Pressed in a menu, Menu goes back to the title that led there (to where Menu was pressed in it, or to its start when it ended), as in Encore's preview; in a menu that no title led to, it does nothing |
| Directional Keys | Use the up, down, left, and right of the round directional pad to move between buttons. The center circle is Enter |
| Playback | Previous Chapter / Stop / Pause / Play / Next Chapter. Below these are **Run the End Action** and a field for the chapter number (**Go to Chapter**) |
| Exit | **Exit Here** (opens the item you are viewing and exits) and **Exit and Return** (returns to before opening). Below them **Render** renders the motion menu that is shown |

![Project Preview playing a title](../images/en/preview/preview-title.png)

- Closing the window with × is the same as choosing **Exit and Return**.
- Titles play with video and audio. When they finish, the End Action runs. Use the arrow keys and Enter for remote
  control functions, and Space to pause (a button or key of the remote pressed while paused plays on from where it
  stopped). The digits 1 to 9 press the menu's button of that number, and there are keys
  for the chapters, Title, Menu and the end action ([19.7](19-shortcuts.md#197-project-preview)).
- The video of a button's **Transition** plays before what the button leads to, as on the disc.
- A Chapter Playlist plays entries in order (each chapter on the timeline up to the next chapter point). A Slideshow
  displays slides for their specified lengths while playing audio clips.

  > **Details**
  >
  > - Chapter numbers follow what is displayed on screen, so Previous / Next Chapter moves from there.
  > - Slides set to "Manual advance" remain on screen until the next chapter (or Enter).
  > - While a slide remains, audio stops just as it does on disc. It resumes from where it stopped when the next chapter
  >   begins.
  > - Slides move with Pan & Zoom, just like on disc. "Scale to Crop" fills the entire screen.
  > - Transitions between slides (every kind, from Cross Dissolve to Iris Round) span across cuts, just as they do in the build.
  >   Their Direction, Reverse, border, Position and Anti-aliasing (how soft the edges are) options are as in the build
  >   too.
  > - If you turn on the subtitle stream, slides created with **Create Subtitle** display their name (and description)
  >   as subtitles, just like on disc.
  > - A Chapter Playlist set to **Shuffle** plays all items once each in a random order. **Random** selects a random
  >   item each time (up to 99 times here), playing them like a standard player.
- Rendered Motion Menus (**File ▸ Render ▸ Motion Menu**) play the background video and Motion Buttons, looping from
  the loop point, just like on disc. Before rendering, or after changing the project, it displays the unrendered menu
  (the first frame of the background) and says **Motion (not rendered)**; **Render** in the control bar renders it, and then it moves. They also play after building a disc with the same cache (HD Blu-ray Motion Menus
  too, and those an earlier version rendered there, which the build takes as they are). After a change the menu does not show, rendering only draws its pictures and takes the one
  made of them before ([Pre-converting](05-assets.md#pre-converting)).
- A menu's **Duration**, **Loop Count**, **Loop Point**, **End Action** and **Override** run as they do on the disc: once
  its time is up, or it has played as often as it should (once, and then as many times more as its **Loop Count** says,
  as in Encore), the menu goes where its End Action leads.

  > **Details**
  >
  > - A still menu without an End Action stays until a button is pressed. A motion menu without one stops on its last
  >   picture when its **Loop Count** is **None**, and otherwise plays again from its loop point.
  > - Moving to another button does not start the time again. Pressing a button without a link does what it does on the
  >   disc: on a DVD the menu starts over (its time and its count), on a Blu-ray it goes on.
  > - The time of a motion menu that is not rendered goes by just the same, while its picture stands still. It does not
  >   while you wait for **Render**.
- A title's picture is shown at its title's size and format (SD for a DVD; on a Blu-ray, the title's own format, HD
  also for an SD Blu-ray's HD titles, SD for an HD one's SD titles: [16](16-bluray.md#the-format-of-each-title)). A clip converted by a build or
  a transcode (**Transcode Now**) plays from the converted video in the build's cache ([14.6](14-build.md#146-about-output); or from
  its located transcoded file), so it looks as it will on the disc (the MPEG-2 of a DVD, and the codec of the Blu-ray
  title; the sound is the source's). A video that the build converts more than once (for a 4:3 title and a 16:9 one, or as
  a clip of a timeline at the bit rate of the timeline's first video) plays in each title as that title's conversion of
  it. A clip not converted yet shows its source footage, and the status
  bar (and the box with the title's name and chapter, when the pointer is over it) says "Source footage (the build
  transcodes it)" (a converted clip, or one that goes on the disc as it is, says "The disc's picture"). Just after
  H.264 is imported for a Blu-ray, while DiscCraft is still reading the file to find out whether it can go on the disc
  as it is (up to about 20 seconds for a 2.5-hour file), its footage plays and the line says "Finding out whether the
  build transcodes it…"; it changes to one of the two once that is known.
- On an interlaced title (a DVD's, an SD Blu-ray's SD title, a 1080i title), interlaced footage at the disc's frame rate (a
  camcorder's DV or 1080i, for example: what a build encodes with its fields kept apart) is shown as a TV shows it, one
  field at a time, 59.94 fields a second (50 for PAL). Motion is as smooth as when the disc plays, with no comb-like
  stripes of two fields on top of each other. So is footage of another frame rate (59.94p from a phone, a 24p movie, 50i
  on an NTSC disc, for example): each field shows the moment it has on the disc. Progressive footage of the disc's own
  frame rate is shown frame by frame.

## 13.2 Monitor (Playing Build Output)

Choose **Window ▸ Monitor** (F9). In the Monitor, use **Open Build Output** to read and play the `VIDEO_TS` / `BDMV`
folder from your exported directory. An ISO image or a DDP image is read in place, without taking its files out. You can use the remote control's directional keys, Title / Menu, Chapters, and
Audio / Subtitles. A Blu-ray's playlist shows its items in turn, each as its own title (a timeline, a slideshow or a
chapter playlist). The remote's chapter keys go through a timeline's chapters and on from its last chapter to the
next item. If you have not built the project, it displays the video and audio of the selected timeline directly
(press Space to play with sound. The subtitles of a subtitle track whose eye is on also appear, in their Color Set
colors; as in Encore, none is on when a project is opened). DTS tracks do not play; the status bar
says so. The remote's Menu button pressed in a menu does what the disc does in a player, where the Project Preview goes
back to the title as Encore's preview does: on a DVD it brings up the root menu of the title set of the title played
last (on a DVD made by DiscCraft, that title's Remote Menu, from its start; before a title has played, title 1's).
