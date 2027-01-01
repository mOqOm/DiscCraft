# 6. Making Timelines

[Contents](README.md) · Previous: [5. Importing Assets](05-assets.md#5-importing-assets) · Next: [7. Making Slideshows](07-slideshows.md#7-making-slideshows)

> **In this chapter**
>
> - Create a title (timeline) from video
> - Join clips and set chapters
> - Add audio and subtitle tracks, and define the end action

## 6.1 Creation

Select a video asset and choose **File ▸ New ▸ Timeline** (Ctrl+T), or **Timeline ▸ New Timeline** (with
no video selected, it lists the project's videos to choose from). If no video is selected, **File ▸ New ▸ Timeline**
makes an empty timeline (named **Untitled Timeline**, then **Untitled Timeline 2** and so on), which opens in the Timeline Viewer; so it does with a
subtitle file selected. With a sound or a picture selected, it makes the timeline **File ▸ Import ▸ Timeline…** makes of
that file: a timeline of sound only (below), or, after **Edit Still Duration**, one of a still clip. Right-clicking an
asset in the Project panel and choosing **New ▸ Timeline** makes the same timeline as with the asset selected, and
right-clicking an empty part of the panel and choosing it makes an empty timeline. As in Encore, the timeline made of an
asset opens in the Timeline Viewer, the Monitor comes to the front to show it, and the keyboard and Properties go to it,
while the Project panel keeps the asset chosen (the panel's **New** and **Delete**, and **New Timeline** again, are of
it). **File ▸ Import ▸ Timeline…** opens its timeline in the Timeline Viewer and the Monitor in the same way, but what is
chosen, Properties and the keyboard stay where they were. A timeline made of a file DiscCraft is still opening (one
just imported, or one chosen in **File ▸ Import ▸ Timeline…**: a long one, or one on a network drive, takes seconds) is
made once the file is open (with **File ▸ Import ▸ Timeline…**, its asset too, in the same **Edit ▸ Undo**), while the
window goes on: the status bar says **Reading ‹name›…** meanwhile, and edits made then follow it. **Stop Reading** on the
status bar meanwhile leaves out the imports and timelines still waiting for their files (on a drive that does not answer,
they would wait for as long as DiscCraft runs); one asked for meanwhile whose file is read already is made all the same.
An edit asked for meanwhile that names items by their place in a list (a button, a text, a chapter, a slide, a clip, a track,
a subtitle, an item of a playlist, or where a link goes) is not made when an edit that waits before it may change their
places (one that deletes, adds or moves items of that list, an **Edit ▸ Undo** or **Edit ▸ Redo**): the status bar says
**Waiting for ‹name›: do it again once the edits before it are made.**, and nothing changes. The edits that wait are
made once no mouse button is held down in the window (a drag is let go first), and the buttons, texts and images chosen
on the Menu Viewer, and what is typed in a button's **Button text** field, stay with their items when those edits move
them. Drag a video from the
Project panel onto an empty timeline and it becomes the first clip. As in Encore, a timeline with neither video nor
audio is built too: its title is 1.28 seconds of black and silence (38 frames on an NTSC DVD), the Monitor shows it
black, and the project check says nothing of it.

A timeline of sound only (**File ▸ Import ▸ Timeline…** of a sound file, as in Encore, or an empty timeline given an
audio track) plays black, with its sound, in the Monitor and on the disc: it lasts as long as its longest audio track,
in the frames Encore's DVD counts for it (a last frame counts once three quarters of it is sound: 8 seconds of sound
make 240 frames of NTSC, 200 of PAL), and its chapter points can go on any frame. The build makes the black video in its
cache; the timeline itself keeps no video. The disc's usage estimate counts its sound with the other titles. **Set
Poster Frame** and **Save Frame as File…** are grey there, as in Encore.

When an audio track goes on past the end of the video, the timeline lasts, as in Encore, to the end of its longest audio
track, in the same frames (sound less than three quarters of a frame longer adds nothing): after the video it plays
black with the sound, in the Monitor, the Project Preview and on the disc, and its chapter points can go on any frame
there. **Set Poster Frame** and **Save Frame as File…** are grey after the video. The build makes the black in its cache
and puts it after the last clip, in the clip's own shape when it goes on a DVD as it is 352 or 704 wide, or as MPEG-1. A
subtitle shown past the video and the sound (of text, or a picture of a VobSub or a `.sup` file) makes the timeline go
on in black to its end in
the same way. When trimming, moving or
deleting an audio clip makes the timeline shorter, the chapter points left past its end stay, as in Encore: the timeline
goes on in black to 12 frames after the last of them, on the disc too. Nothing new can be put there. A file put in the
place of a clip's or a sound's with **Replace Asset…** that is shorter leaves the timeline as long as it was (5.3): it
goes on in black after the last video clip, or after the sound, drawn on the end of that clip (of the audio clip, for a
sound, as in Encore), dark with lines across it; chapter points can go on any frame there (see the trimming below for
the out edge at its end). A video clip put after the last one starts after the black, and an audio clip put after a
sound's black on its track starts after it.

A video's own sound goes on past its pictures in the same way, as in Encore, when the video is a program stream (`.mpg`,
`.vob`) or a QuickTime movie (`.mov`) whose sound goes on for a second or more after its last picture: its audio clip is
as long as its sound. After a program stream's pictures the timeline plays black with the sound, in the Monitor, the
Project Preview and on the disc, and a video put after such a clip (dragged onto the timeline) goes after the end of its
sound, with a gap in front that plays black, as Encore places it. A QuickTime movie's video clip is as long as its sound
too, as Encore makes it: its last picture stays on to the end, in the Monitor, the Project Preview and on the disc, and a
video put after it goes right after it. Its H.264 that a Blu-ray takes as it is still goes on the disc as it is: only the
pictures after its last one are encoded. The sound of other files (MP4, AVI, MKV, a transport stream) ends with their
last picture, as Encore cuts it, and so does sound that goes on for less than a second (as most recordings' does), so
that recordings put one after the other stay joined. The videos of a project made with an earlier version keep ending
their sound with their pictures, so that the project and its disc stay as they were; a video imported into it now has
all of its sound.
DiscCraft reads how long the sound of a program stream or a QuickTime movie goes on when the file is imported or put in
with **Replace Asset…**, without keeping the window waiting, and only a video whose sound is found to go on so makes the
project one that 0.1.0-alpha.30 does not open ([2.3](02-getting-started.md#23-saving)); other movies, such as most phones'
videos, leave it one that alpha.30 opens.

A picture (**File ▸ Import ▸ Timeline…** of a picture file, as in Encore) makes a timeline of its name with one still
clip. First **Edit Still Duration** asks how long the picture is shown, in whole seconds (**Still duration:**, the one
in **Preferences ▸ Timelines** to start with). As in Encore, **OK** keeps the seconds typed as that preference, and
**Cancel** puts the picture on all the same, for the preference's length. With **Don't show again** ticked, the next
pictures go on for that length without asking, until **Reset Warning Dialogs…** in **Preferences ▸ General**. A picture dragged from the Project panel onto a timeline is
asked for in the same way and goes on after its clips as a still clip, with a chapter point at its head. A still clip's
end can be dragged to any length, and its chapter points go on any frame. Choose a still clip to set how its picture
fills the frame under **Scale:** in its **Still Clip** sheet of the Properties panel (**Scale and Apply Matte**, the
first, **Scale and Crop** or **Do Not Scale**, as for a slide), as in Encore. The Monitor and the disc show the picture placed that way on the title's frame (the HD frame on a
Blu-ray Disc's HD title); the build makes a video of it in its cache, and the project keeps the picture. With a still
clip chosen in the Timeline Viewer, **Edit ▸ Edit Original** (Ctrl+E) opens its picture in the app that edits it, as in
Encore.

![Edit Still Duration, asked for a picture dragged onto a timeline](../images/en/timelines/still-duration.png)

![Timeline window opened](../images/en/timelines/window-timeline.png)

The times of a timeline count frames at the rate its first video clip (the first in time) is converted to, in the
window as in the commands ([25](25-commands.md#25-command-reference)), as Encore's timeline does. On an NTSC DVD that
is 29.97 (`00;00;04;12`), or 23.976 (`00:00:04:12`) when the clip is made film: a 23.976 preset, or **Automatic** for a
progressive video of 23.976 or 24 pictures a second whose frames are not blended
([Transcode Settings](05-assets.md#transcode-settings)); on a PAL DVD 25. On a Blu-ray Disc it is the format of the clip's titles
(1080p and 720p 23.976: 24 a second; 720p59.94: 60 a second; 1080i29.97: 29.97; 1080i50 and 720p50: 25 and 50; SD: 29.97
at 720×480 and 25 at 720×576). Stills and sound are not counted, and a timeline with no video clip counts the disc's (an HD Blu-ray's
format's, otherwise the TV standard's). The rate follows the clips as they are: putting another clip first, deleting
or moving one, and choosing another transcode preset change it at once. On an NTSC DVD, whether a video is film is
looked at on a thread of its own (a second or so for a long file): an edit that gives a time on the timeline meanwhile
(a chapter point or a poster frame, for one) waits for it without holding the window, with **Reading ‹name›…** in the
status bar, and is made once it is known, as one **Edit ▸ Undo**. Only 29.97 drops frame numbers and is written
with semicolons; the other rates (59.94 too) are written with colons. So do the Timeline Viewer's ruler and times, the
Monitor's, the times in the Properties panel (of chapter points, poster frames, clips and subtitle clips), the Chapter
Playlist's, those the project check gives and the Project Preview's; a time typed there is read in them, ← / →,
Ctrl+wheel and a drag of the time step one of them at a time, and a dragged clip snaps within 11 of them. The Project
panel's and the Timelines panel's **Duration** and the timeline's **Duration:** give its length in them too (an asset's
row, in its file's own frames, as Encore's Project panel does). The clips and chapter points themselves stay on the TV
standard's frames (29.97 or 25 a second): on a 720p59.94 title a chapter point goes on every other frame of the title
(`00:00:04:12`, not `00:00:04:11`).

A time typed in can be digits alone, read from the right as frames, seconds, minutes and hours (`100000` is 10 minutes);
frames past a second's carry into the seconds (`00;00;04;35` is `00;00;05;05` at 29.97). At 29.97, a time with a colon
anywhere in it counts every frame number (`00:10:00:00` is the 18,000th frame, `00;10;00;18`), and one with semicolons
only, or digits only, counts them as drop-frame timecode does; at the other rates the separators do not matter, as in
Encore.

The timeline sheet of the Properties panel shows the aspect ratio, the **Encoded Size** (its share of the disc, as
estimated after **Refresh Usage** in the Build panel), the **Video** and more. With a clip chosen, the Properties panel
shows the clip's sheet instead, as Encore's does: **Video Clip**, **Still Clip**, **Audio Clip** or **Subtitle Clip**
([26.2](26-screen-reference.md#262-properties-panel)).

![The Video Clip sheet of a clip chosen in the Timeline Viewer](../images/en/timelines/properties-clip.png)

For works edited in FilmCraft, you can use **Timeline ▸ New Timeline from FilmCraft Sequence…**. You can also add
sequence markers as chapter points to the open timeline using **Timeline ▸ Import FilmCraft Markers…**.

<!-- new-page -->
## 6.2 Multiple Video Clips

Dragging another video into the Timeline Viewer places it immediately after the previous clip, creating a chapter at the
junction (up to 99 clips per title).

> **Details**
>
> - The audio for each clip is placed alongside it: on the Audio Track for that clip's audio (the previous clip's audio
>   is cut at the junction), or in a new Audio 1 track if the timeline has no audio tracks. A clip with several audio
>   tracks (two languages, for example) continues each of them. Where it has fewer, its first is played; where it has
>   more, a track is added.
> - For multi-clip titles without audio tracks, the audio from each clip plays during preview and on the disc.
> - Clips and their adjacent audio are linked. Trimming, moving, or deleting a clip affects its audio similarly, and the
>   audio of subsequent clips moves with them. Chapters and subtitles follow the clips too
>   ([11.1](11-subtitles.md#111-import)).
> - The audio clips of a track never overlap. A clip you move stops where its audio meets another audio clip on the
>   track; audio that runs into the next audio clip is cut there. If a trim or a deletion would cover an audio clip
>   entirely, it is refused: move or delete that audio clip first.
> - Drag the edges of a clip to trim it. A trim of its start, and of the end of a clip with another after it, leaves a
>   gap as long as what it cut, and the other clips and the chapters stay where they are (chapters and subtitles on the
>   part cut off go; the chapter at its start moves to the new start). A clip lengthens only as far as the clip before or
>   after it (its start, as far as the start of the timeline). The end of the last clip makes the title shorter or longer;
>   when the sound or the subtitles go on past the video, they and the chapters after the video stay where they are.
>   When the timeline keeps black after the last clip (a shorter file put in its place), the clip's out edge is at the end
>   of that black, as in Encore: dragged in, it takes off as much of the black, and past the clip's own end it trims the
>   clip and the black goes. It does not draw the black out further. Deleting the last clip takes its black with it. An
>   audio clip that keeps black after its sound (a shorter sound put in its place) reaches to the end of that black, as
>   in Encore: its out edge dragged into the black, or past it, changes nothing, and dragged into the sound it trims the
>   clip and the black goes. The black moves with the clip, goes when the clip or its track is deleted (it stays when the
>   last video clip is deleted), and takes no other audio clip.
> - For MPEG-2 files that go directly onto the disc, cut points snap to the start of a Group of Pictures (GOP).
> - Just after such a file is imported (or the project opened), DiscCraft reads where its GOPs start, a few seconds for a
>   long file. A chapter, trim or move made then (and an Alt step to the next GOP in the Monitor) waits for that read
>   without holding the window: **Reading ‹name›…** shows in the status bar, and the edit is made once the file is read,
>   as one **Edit ▸ Undo**. Edits made meanwhile follow it in order, each on what was chosen when you made it (a **Delete**
>   removes the item chosen then, not one still being imported). A save meanwhile saves the project as it is, without
>   them (**Saved: ‹path› (without the edits waiting for ‹name›: they are made once it is read)**); once they are made the
>   project has unsaved changes again. Closing the project or DiscCraft, opening or making another
>   project, **Build**, **Transcode Now** and **Render** wait for them too, with **Reading ‹name›…** and **The edits made
>   while it is read are made first, then DiscCraft goes on.** in a dialog; its **Cancel** gives up waiting (the edits are
>   still made once the file is read).
> - For such a transport stream (`.ts`, `.m2ts`), where its GOPs start is read when the first chapter, trim or move needs
>   it (about a second for a 30-minute file, read again in each session): that edit waits in the same way, with
>   **Reading ‹name›…**.

- MPEG-2 clips that do not require conversion can be passed through as trimmed.
- Clips requiring conversion (such as H.264) can also be joined and built. On DVD (and SD Blu-ray), cuts occur exactly
  at the trimmed frame positions (conversion starts a GOP there). If you adjust the trim, the file is reconverted during
  the next build.
- On HD Blu-ray, H.264 files recorded directly ([5.1](05-assets.md#51-how-to-import)) are trimmed at keyframes. Other
  clips are encoded to H.264 and joined at IDR frames, so they are trimmed exactly at the specified frame.
- The first clip can also be deleted (the second clip becomes the new first).
- Dragging a clip body left or right moves it. Gaps created between clips play as black on the disc, and in the
  Monitor for as long as they last (an audio track's sound goes on). With the playhead in a gap, **Set Poster Frame** and
  **Save Frame as File…** are greyed out, as in Encore. Clips cannot overlap with adjacent ones.
- Right-clicking a clip: **Clear Video Clip** removes the clip and leaves the space empty (subsequent clips and their
  chapters do not move). **Ripple Delete** removes the clip and shifts subsequent clips to fill the gap. The only clip
  goes too, as in Encore: the video track is then empty.
- Clicking a clip (video, audio or subtitle) selects it, indicated by a white border. Pressing **Edit ▸ Clear** (Delete)
  removes the selected clip (for video, this is the same as Clear Video Clip; an audio or a subtitle clip is removed
  from its track, which stays, as in Encore, even when it was its last clip: **Timeline ▸ Delete Audio Track** deletes
  the track, [11.2](11-subtitles.md#112-editing)). While the Timeline Viewer is in use, as in Encore, **Edit ▸ Clear**,
  **Cut**, **Copy**, **Ripple Delete** and (on a timeline without subtitle tracks) **Duplicate** are grey with nothing
  selected, and **Rename…** is always grey (the timeline itself is copied, duplicated and renamed in the Project
  panel). A selected video or audio clip can also be cut (removed as Clear removes it) and copied (nothing is kept to
  paste), and **Edit ▸ Ripple Delete** (Shift+Delete) removes the selected clip and shifts subsequent clips (an audio
  clip's track closes up). A selected subtitle clip can also be cut, copied, pasted at the playhead and ripple
  deleted, which moves up only the subtitle clips after it on its track, and **Edit ▸ Duplicate** copies the subtitle
  track shown in the Monitor, as Encore's Duplicate Track ([11.2](11-subtitles.md#112-editing)). These edits change only
  the clip's own track, also when another track shows the same subtitle file (as in Encore, each track is its own). Clicking
  an empty place of the tracks or a chapter point deselects everything; the playhead stays where it is (click or drag
  the ruler to move it).
- Several clips can be chosen together, as in Encore. **Shift+click** adds a clip (video, audio or subtitle, of any
  track) to those chosen, or takes a chosen one away. Dragging from an empty place of the tracks draws a box: the clips it
  touches are chosen (with Shift, added or taken away). **Select All in Track** on the right-click of a track's heading,
  or a double-click on the heading's name, chooses every clip of that track; **Edit ▸ Select All** (Ctrl+A) chooses every
  clip and every chapter point of the timeline while the Timeline Viewer is in use, and **Edit ▸ Deselect All**
  (Shift+Ctrl+A) none. **Shift+click** on a chapter point's flag adds it to what is chosen, or takes it away. A click on
  one of the chosen clips keeps them chosen.
- Dragging one of the chosen clips moves them all by as many frames, and dragging an edge of one trims that edge of each
  by as much (each as far as its own trim lets it: a video clip to a GOP start where it snaps). They move together: they
  stop at the start of the timeline and where one of them would meet a clip that is not chosen (Encore pushes that clip
  aside, and with a clip of another kind the group falls apart; DiscCraft does neither). They snap as Encore's do,
  whatever **Snap subtitle clips:** is: the edge of one of them nearest to an edge on its own track (of a clip that is not
  chosen, where a chosen one was, or the start of the timeline) goes onto it within 15 points or 11 frames, whichever is
  more (a short drag goes back; an audio clip snaps on its own audio track only, and subtitle clips snap to the other
  subtitle clips only with **Snap subtitle clips:** on in **Preferences ▸ Timelines**; a dragged edge does not snap). A
  single video or audio clip dragged snaps the same way.
  **Edit ▸ Clear** (Delete), **Edit ▸ Cut** and the right-click's **Clear** remove them all;
  **Ripple Delete** (Shift+Delete) removes them and closes each track up on its own. Each of these is one step of **Edit ▸
  Undo** (**Move Clips**, **Trim Clips**, **Clear Timeline Objects**, **Ripple Delete**). As in Encore, **Copy** keeps
  nothing of several clips to paste, and with subtitle clips alone **Cut** and **Copy** are greyed out. As in Encore, the
  last video clip goes too (the video track is left empty), an audio track whose clips all go stays, empty, and the chapter
  points chosen go with the clips (the first stays). As in Encore, the chapter points chosen move with the clips (one
  inside a chosen video clip with it, the others as far, to a GOP start), and **Ripple Delete** removes them too (the first
  stays, and the other chapter points do not move). Chapter points chosen alone move together by a drag of one's flag,
  and **Delete** removes them; the arrow keys move the playhead and not them, and a box does not choose them. The
  Properties panel shows the sheet of the clips chosen (their shared values; a **Duration:** or **In point:** typed in the
  **Subtitle Clip** sheet goes to each subtitle clip chosen: [11.3](11-subtitles.md#113-appearance)); with clips of
  different kinds, or clips and chapter points, chosen, it shows **Mixed Selection**, and with chapter points alone,
  Encore's **Chapter** sheet of them all (a name they do not share reads **<< ‹n› Values >>**; a name, an end action or
  an override set there goes to each).
- For program stream (`.mpg` / `.vob`) and transport stream (`.ts` and the like) clips, chapters and trims also snap to
  GOP boundaries.
- Chapter snapping is decided clip by clip. In a clip that is converted, a chapter stays at the frame where you set it
  (but for the MPEG-1 and MPEG-2 files below),
  and the conversion starts a GOP there, so that a player starts the chapter at that frame (also a frame after the clip's
  start, after another chapter or before the clip's end, and in the black of a gap on an HD Blu-ray);
  in an MPEG-2 clip that goes onto the disc as it is, it moves to the start of a GOP of that clip. A chapter that a
  moved, trimmed or added clip comes under (one set in a gap or past the end) goes to the GOP start of the clip nearest
  to it, without passing another chapter, where Encore's DVD build puts it. Where two chapters come
  to be in one GOP on a DVD (they were set while the clip was to be converted, for example), one starts at the GOP beside
  it, and the project check says so.
- In clips of MPEG-1 and MPEG-2 program stream and elementary stream files (`.mpg`, `.m2v` and the like, at the disc's
  frame rate), chapters go to a GOP start of the file also where it is converted (set to be transcoded, an SD file on an
  HD Blu-ray, and so on), as in Encore: the conversion starts a GOP there. H.264, DV and other files do not snap. Where
  chapters snap, **Add Chapter Point** puts one at the GOP start at or before the playhead (the next one when a chapter
  is there; when the one it goes to is less than 0.4 seconds from a chapter point, the one after that, none when that one
  is too or has a chapter, and the same one where no GOP start is after it), and dragging a flag or typing its **In:** in
  Properties puts it at the nearest GOP start, or leaves it where it was when another chapter is there, as in Encore.
  Chapters set before do not move when the project is opened or its authoring mode changed.

![A box dragged from an empty place of the tracks: the clips it touches are chosen](../images/en/timelines/marquee.png)

Dropping audio and subtitle assets into the Timeline Viewer places them in the first Audio Track / Subtitle Track.

## 6.3 Chapter Points

- Choose **Timeline ▸ Add Chapter Point** (`*` on the numeric keypad) at the playhead position.
- **Add Chapter Point** and `*` go by the panel you are working in, as in Encore: they add it to the timeline in the
  Timeline Viewer while you work there, or to the timeline the Monitor shows while you work in the Monitor (not in a
  preview; at once, as its **Add Chapter** does, also with its frame maximized, and the panels stay as they are).
  Working in another panel (the Project, Menus or Timelines panel, the Menu or Slideshow Viewer, the Flowchart), the
  row is grey and `*` does nothing, whatever is chosen: click the Timeline Viewer first, or open the timeline (a
  double-click or Enter in the Project panel, and a double-click or **Open** in the right-click menu of its box or its
  item in the tray of the Flowchart, puts you to work in its viewer).
- With the playhead on a chapter point (the first is at the start), **Add Chapter Point**, the Monitor's and the Timeline
  Viewer's **Add Chapter** are grey and `*` does nothing, as in Encore.
- As in Encore, a chapter point is added 0.4 seconds or more from the others, in the frames of the timeline's timecode
  (12 frames of 29.97, 10 of 25 and of 23.976, 24 of 59.94):
  **Add Chapter Point**, `*`, **Add Chapter** and **Add Chapter Point Here** put one that would be nearer to the chapter
  point before it 0.4 seconds after that one, else one nearer to the chapter point after it 0.4 seconds before that one
  (where chapters snap, on the next GOP start, as above), and add none, saying nothing, where that place is nearer to one
  too.
- A timeline takes up to 99 chapter points, on a DVD and on a Blu-ray Disc: with 99, **Add Chapter Point**,
  **Add Chapter Point Here** (the right-click on the Timeline Viewer), the Monitor's and the Timeline Viewer's
  **Add Chapter** are grey and `*` does nothing, as in Encore.
- You can also move chapter points by dragging the flags below the ruler in the Timeline Viewer. As in Encore, a chapter
  point dragged, or given an **In:** in Properties, 0.4 seconds or less after the start of the timeline or before its
  end, past its end, or less than 0.4 seconds from another chapter point stays where it was, and nothing is said.
- Use **Add Chapter Points at Interval…** (default 5 min) to add them in bulk.
- If an MKV or MP4 file contains chapters, they become chapter points when creating a timeline from that file (names are
  also imported). To import later, use **Timeline ▸ Import Chapters from Source**.
- Select a flag and press **Edit ▸ Clear** (Delete) to remove that chapter.
- Links to chapters from buttons, end actions, items in Chapter Playlists, and parental level chapters remain pointing
  to the same chapter even if you add, move, or delete preceding chapter points. If the chapter itself is deleted, links
  become unset (the project check reports them), and items in Chapter Playlists are removed.
- Name chapters in Properties (if empty, they display as "Chapter N"). Use **View ▸ Show Chapter Names** (Ctrl+8) to
  display names on the timeline.
- Set a poster frame using **Timeline ▸ Set Poster Frame** (Shift + `*` on the numeric keypad), which captures the image
  at the playhead position. It stays on that image when you trim, move, or delete clips (if the image is cut off, the
  chapter shows its first frame again).
- Below the poster frame, a line, then the chapter's **End Action:** and **Override:**, as in Encore: where the disc goes
  once this chapter has played (not set: on into the next chapter), and where it goes after the title the End Action
  plays (grey until the End Action plays a timeline, slideshow or playlist; it has no **Last menu**). They work as the
  timeline's ([6.5](#65-end-action-override-remote-menu)), with the same pick whip, ▶ and **Specify Link…** (its
  **Link Back to Here** is the chapter itself). A chapter playlist plays its chapters without them, as Encore's does.
  In a playlist, as in Encore, the timeline ends as an item at the end of the first chapter with an End Action from
  where the item starts, and the playlist goes on with its next item without that chapter's End Action and Override.
  On a Blu-ray the timeline is split into parts after each chapter with an
  End Action, as Encore splits it; unlike Encore's, it stays one title (the other titles keep their numbers), and an
  override pending from what led to the timeline goes first, as on Encore's Blu-ray. A timeline with parental chapters
  ([14.4](14-build.md#144-region-and-parental-level)) is split the same way in each of its versions, as on a DVD. Next on
  the last chapter of a part (a chapter that is not the timeline's last) does nothing on a player, and the part plays on to
  its end; so does the preview of a built disc (`preview.key`'s `next`). The Project Preview goes on to the next chapter, as
  on a DVD.

![Timeline Viewer: Flags below the ruler are chapters, subtitle tracks are below](../images/en/timelines/timeline.png)

DVD supports up to 99 chapters per title. For menus linking buttons to chapters for scene selection, see
[Scene Selection Menus with Images](17-advanced.md#171-scene-selection-menus-with-images).

<!-- new-page -->
## 6.4 Tracks

**Timeline ▸ Add Audio Track… / Add Subtitle Track…** adds one track at a time at the bottom. Clicking a track's heading
chooses it: one audio track and one subtitle track are chosen at a time, their headings drawn lighter and their names in bold (the video's too); a new track is the
chosen one, and the speaker and the eye choose theirs too. **Delete Audio Track / Delete Subtitle Track** removes the
chosen track (the next one is then chosen in its place), and **Timeline ▸ Bring Tracks Into View** (Alt+Ctrl+T) scrolls
the tracks just far enough to show the chosen audio and subtitle tracks, as in Encore. Right-clicking a heading chooses
its track too and opens Encore's menu of the heading: **Add Audio Track…** and **Delete Audio Track** on an audio track's,
**Add Subtitle Track…**, **Delete Subtitle Track**, **Import Subtitles**, **Export Subtitles** and **Fix Gaps**
([11.2](11-subtitles.md#112-editing)) on a subtitle track's, and on each, after a line, **Select All in Track**, the video heading's only item (it chooses
the clips of the track: [6.2](#62-multiple-video-clips)). As in Encore, a project as it is opened shows none of its subtitle tracks in the Monitor and
has none chosen (**Delete Subtitle Track** is then grey): the eye of a subtitle track shows it, and a subtitle track
added is shown and chosen. In the **Disc** panel (same as Properties when nothing
is selected), **Set Audio** and **Set Subtitle** choose the default audio track to hear and subtitle to display. In the Monitor, use the speaker button in the
header to select the track to hear.

When a track's file contains multiple audio streams (e.g., different languages in MKV, second stereo pair from a
camcorder), select the stream used by the track via right-click on the track ▸ **Sound Stream** ▸ **Stream 1**, **Stream
2**, etc. The disc and Monitor use this stream. Timelines created from such files initially have separate tracks for
each stream. A clip that plays a stream other than its file's first displays **(Stream 2)** after its name. A clip whose
file does not have the track's stream plays the first one.

The sound of a MOV from a professional camera or an editing program is often one mono track for each channel. Two such
tracks of plain samples (PCM) that are alike in rate, length and language are the left and the right side of one stereo
track: the timeline gets one audio track for both. Its stream is the first of the two. The second one can still be
chosen, and is heard alone. When the MOV names the speaker of each track (a film's 5.1 in six mono tracks, for example),
all of them are one 5.1 track instead, in whatever order they are; a stereo mix behind them is a track of its own.
Compressed tracks (AAC) are put together only when the file names them.

Audio clips on a track can be moved left or right to adjust their start position (in frames). The beginning of the track
becomes silent by the amount moved. For Dolby Digital (AC-3) files, and Dolby Digital in a video, silence is
prepended in the same format without re-encoding. WAV files have silence added and remain PCM. Other audio formats have silence added and are converted to
Dolby Digital.

> **Details**
>
> - A moved DTS clip stays as it is too, with silence of the same format before it.
> - Dragging the left or right edge of a clip trims it (in frames).
> - Remaining audio stays at its original position, so trimming the start moves the clip's beginning with it.
> - Dragging edges outward restores the file to its full length from start to end.
> - Trimmed Dolby Digital (of a file of its own, or in a video) is cut only at frame boundaries (32 ms) without
>   re-encoding. Trimmed WAV files remain PCM. Other audio is cut and converted to Dolby Digital.
> - Trimmed DTS is cut only at frame boundaries (10.7 ms) without re-encoding.
> - Monitor and Preview also play the trimmed range.
> - You can place multiple clips on one track (up to 99): Right-click the track at the desired start position and choose
>   **Add Audio Clip Here ▸** from a project audio file, or drag an audio file from the Project panel to the track row
>   (wherever it is dropped on the row, it is butted on to the end of the track's last clip, and a line marks that
>   place; dropping outside the track row creates a new track).
> - Each clip displays the waveform of its respective file.
> - Clips cannot overlap: Overlapping additions are rejected, dragged clips stop at adjacent clips, and edges do not
>   cross adjacent clips. When less than one frame of an added file does not fit in front of the next clip, the clip
>   ends where that one starts.
> - **Clear Audio Clip** (right-click a clip) removes that clip. When it was the track's last, the track stays, empty, as
>   in Encore: the disc has the track, silent.
> - On the disc, the track becomes a single stream: Each clip's file range is placed at its position, with silence in
>   between.
> - If all clips are WAV, the result is PCM.
> - If all clips are Dolby Digital with identical format (bitrate and channels), they are joined frame-by-frame without
>   re-encoding (positions are in 32 ms units).
> - If all clips are DTS of identical format (channels and sampling rate), they are joined frame-by-frame in the same way
>   (positions are in 10.7 ms units). DTS cannot be on one track with other sound.
> - Other combinations are decoded and remade into Dolby Digital.
> - Monitor and Preview also play clips at their respective positions.

The limits are 8 audio tracks and 32 subtitle tracks.

## 6.5 End Action, Override, Remote Menu

The Timeline sheet in Properties has three link fields and a field for the Blu-ray pop-up menu.

![Timeline Properties](../images/en/timelines/properties-timeline.png)

| Field | Meaning |
|---|---|
| End Action | Destination after playing to the end (Menu, another Timeline, Slideshow, Playlist, Chapter Playlist, **Last menu** or **Stop**). In a project without menus, **Last menu** stops playback there, and the project check says so |
| Override | Destination after the End Action target finishes (e.g., Warning → Main Movie → Extras Menu flow) |
| Remote Menu | Menu displayed by the remote control's Menu button |
| Pop-up Menu | On a Blu-ray, the menu shown over the video by the remote control's Pop-up Menu button while the timeline plays. Only menus with **Set as Blu-ray Pop-up Menu** are listed ([16.1](16-bluray.md#161-pop-up-menus)) |

There are five ways to set links ([Five Ways to Link Buttons](17-advanced.md#177-five-ways-to-link-buttons)). The three
fastest methods:

- Drag the circle (pick whip) on the left of the field to an item in the Project panel, a box in the Flowchart, a
  chapter marker's flag in the Timeline Viewer (that chapter; as in Encore, the flag itself, not the clip under it),
  or a button in the Menu Viewer (that button). While you drag,
  a line runs from the circle to the pointer in Encore's colours, mixed with what lies under it (yellow-green over the
  dark panels, blue over white). A destination a drop links to is marked by its kind (a Project panel row shaded and
  framed, a button lit and framed, a chapter marker's flag framed in black, a Flowchart box edged in gold), and over a
  place a drop cannot link to the pointer shows a no-entry sign (Esc cancels). Hold it near the edge of a list or the
  Flowchart to scroll.
- Choose **Object ▸ Specify Link…** (Ctrl+L) to select from a dialog.
- Drag from node to node in the Flowchart.

Like a button's link, the End Action and Override can also switch the audio and subtitle tracks as they jump to their
destination. Choose them with **Audio:** (**No Change** or 1–8) and **Subtitle:** (**No Change**, **Off** or 1–32) in the
**Specify Link…** dialog (also opened by **Specify Link…** in the field's ▶); the field then shows the numbers after the
destination, such as ", A3, S2" ("SX" when the subtitles are turned off, as in Encore). Changing only the destination,
from the field's list or with the pick whip, keeps the numbers, and deleting the Override removes them. The End
Actions and Overrides of slideshows, chapter playlists and menus, and the End Actions of playlists, work the same way.

As in Encore, the other links whose **Specify Link…** has **Audio:** and **Subtitle:** switch the tracks too: the
**Remote Menu** as the remote's Menu button brings up its menu (a DVD's; a slideshow's too), a button's **Override**
([9.2](09-menus.md#92-buttons)), the disc's **Override** and the **Title Button**
([10.1](10-navigation.md#101-first-play-and-title-button)), and each item of a playlist as it starts
([8.1](08-playlists.md#81-playlist)). Clearing the Title Button, or setting it to **Stop**, removes its numbers, as in
Encore. A title's **If Not Allowed** has none (it is DiscCraft's own; Encore has no such field).

![Dragging a menu's End Action pick whip onto one of its buttons (the line, the button lit and framed, a gold frame round the field)](../images/en/timelines/pick-whip.png)
