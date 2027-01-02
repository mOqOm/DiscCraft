# 5. Importing Assets

[Contents](README.md) · Previous: [4. The Screen](04-screen.md#4-the-screen) · Next: [6. Making Timelines](06-timelines.md#6-making-timelines)

> **In this chapter**
>
> - Import video, audio, images, and subtitles
> - Learn which files can be read and which are converted
> - Set conversion options for each asset

## 5.1 How to Import

- **File ▸ Import ▸ Asset…** (Ctrl+I)
- Drag and drop files into the window (dropping a folder extracts the media files inside it; up to 500 items at once).
  The status bar says what could not be imported.
  A DiscCraft project (`.dcproj`) dropped by itself is opened instead
- **File ▸ Import ▸ Timeline…** (Shift+Ctrl+T): Creates an asset and a timeline for each selected video, sound file or picture
  (a sound makes a timeline with no video and the sound on Audio 1, which plays black; a picture a timeline of one still
  clip, after **Edit Still Duration**: [6.1](06-timelines.md#61-creation)). The last one made opens in the Timeline Viewer
  and the Monitor; what is chosen stays chosen
- **File ▸ Import ▸ Slideshow…** (Shift+Ctrl+G): Creates one slideshow with the selected images as slides, in the order
  of their file names
- **File ▸ Import ▸ Blu-ray…**: Creates timelines from Blu-ray playlists (for example, when converting a Blu-ray to DVD
  or rebuilding menus). Select a disc drive, a folder containing `BDMV`, or a mounted disc image to see a list of
  playlists. The longest main playlist is selected by default.

  > **Details**
  >
  > - Clips are cut to the played range and arranged in order, with chapter points and audio tracks for each audio
  >   format (LPCM, AC-3), in the disc's order. Languages match those on the disc. Dolby Digital goes on the new disc as
  >   it is; LPCM is converted to Dolby Digital when it is built, as the sound in other video files is (448 kbit/s for
  >   5.1, 192 kbit/s for stereo). The operations the disc prohibits while the playlist plays (fast forward, for
  >   example) are prohibited on its timeline too; **Timeline ▸ Set Timeline User Operations…** changes them. DTS sound (of DTS-HD, its core) is
  >   taken out of the disc with the subtitles as a `.dts` and becomes an audio track that goes on the disc as it is
  >   (DiscCraft does not play it in the monitor). Dolby TrueHD sound is taken out the same way as a `.ac3` of the
  >   Dolby Digital (AC-3) it carries beside its own, and becomes an ordinary Dolby Digital audio track; a TrueHD
  >   stream without Dolby Digital in it is not imported, and the status bar says so. DTS-HD LBR is not imported; its
  >   name appears in the status bar.
  > - The audio and the subtitles are those of the playlist's longest clip. Audio that a short logo in front of it has
  >   not got starts after the logo (DTS cannot start partway: it is left out, and the status bar names it).
  > - Subtitles (PG) are imported as subtitle tracks. They are extracted in the background after the timeline is
  >   created and while you continue working (this can take a few minutes for discs in a drive). In a DVD project the
  >   build turns them into DVD subtitles (four-color pictures).
  > - A damaged playlist or clip information file is read from its copy in `BDMV/BACKUP`. A clip file that is cut short
  >   (its copy was not finished) is not imported, and the message names it.
  > - Encrypted discs cannot be read. Clips open in the background, so it may take about a minute for the picture to
  >   appear.
  > - **Make the disc's menu a menu too** (on by default): Uses the first menu displayed by the disc as a draft for a
  >   menu of the project. A still menu becomes a menu with that picture, a moving one a motion menu of
  >   its video and audio, with the disc's loops and end action. A menu's sound is LPCM or Dolby Digital:
  >   menu sound in DTS or Dolby TrueHD is left out (the menu is silent), and the status bar names it. Lettering that
  >   the disc draws with the buttons becomes a picture over the background. Buttons that play something are placed in
  >   the same position, highlighted with the disc's highlight shape, and linked to that chapter, with the audio and the
  >   subtitles they choose as they play it, and **Auto Activate** where the disc has it. Buttons that only change
  >   settings (subtitles, commentary, pages) or open another menu are not placed. The disc starts from that menu, and
  >   titles go on to what the disc plays after them (the film after a button's transition, the next episode), or return
  >   to the menu. Adjust buttons manually or with an AI agent (MCP). The disc's other menus and its titles' pop-up menus
  >   are not made: the titles have no pop-up menu, and the status bar names the playlists whose pop-up menus were left
  >   out.
  >   The audio and the subtitles the disc chooses before its menu become the disc's **Set Audio:** / **Set Subtitle:**
  >   when the project has none (not those of a disc that chooses them by the player's language).
  > - **Also what it plays before the menu (warnings, logos)** (off by default, with **Make the disc's menu a menu
  >   too**): What the disc plays before its menu becomes timelines that the disc plays first (its **First Play**), one
  >   after another, and then the menu. The operations the disc prohibits while they play (such as skipping a warning)
  >   are prohibited on those timelines too; **Timeline ▸ Set Timeline User Operations…** changes them. A disc that
  >   plays the same thing again before its menu brings it in once, and at most 16 come in.
  > - The MPEG-2 of SD discs goes onto a DVD as it is, and its chapters start at its GOPs. Two chapters in one GOP
  >   appear in the project check.
- **File ▸ Import ▸ Menu… / Pop-up Menu… / Menu Page…** (Shift+Ctrl+I / Shift+Ctrl+K / Shift+Ctrl+U): Converts layered
  PSD files (or PhotoCraft `.pcraft` files) into menus. Only the menu appears in the Project panel (the PSD is part of
  the menu, not listed as an asset; deleting the menu deletes the PSD). Projects from previous versions that listed such
  PSDs as assets will convert to this format when opened.

### Large Files

You can continue working immediately after importing large videos spanning several hours (tens of GB in mkv or mp4).
While opening in the background, "Reading media…" appears in the status bar. Once open, length, dimensions, thumbnails,
and size estimates are filled in.

> **Details**
>
> - Length, dimensions, and thumbnails for files opened once are remembered, so you do not have to wait when reopening
>   that project (as long as the file location, size, and modification date remain the same).
> - For mkv (H.264), length, dimensions, and frame rate are read from the beginning of the file, so size estimates
>   appear immediately.
> - Monitor and menu images, and timeline clip images, remain empty until opening is complete. Monitor images decode in
>   the background, so they appear as soon as they are ready, even while dragging the playhead.

### Interlaced Video

Interlaced video from camcorders, recorders or editing software (1080i, 576i / 480i; MPEG-2, H.264, ProRes and others)
can also be read. If it matches the frame rate of the DVD, the two fields are kept separate when placed on the DVD,
preserving the smooth motion of the original. Progressive 59.94p or 50p video also keeps the smooth motion of the
original on a DVD or a 1080i Blu-ray. Film (23.976 or 24) and video of another frame rate than the disc's move evenly
too: no picture stays twice as long as the others.

> **Details**
>
> - H.264 can be decoded as field pictures or MBAFF frames, and images appear in thumbnails and the monitor.
> - Video with the same frame rate (NTSC: 1080i 59.94 or 480i; PAL: 1080i 50 or 576i) is scaled field by field and
>   recorded as interlaced in the original field order. Encoding predicts the two fields separately for moving parts
>   (with **Use Maximum Render Quality**, when the height changes, each field's moment is first made a whole picture,
>   with the frames before and after it, then scaled with the filter and woven back into fields: still parts take the
>   lines of both fields, so fine detail stays).
> - The same applies when converting to Blu-ray interlaced formats (1080i 59.94 / 50 and SD). Video where the bottom
>   field comes first remains as bottom-field-first.
> - On an NTSC SD Blu-ray, slideshows, and in H.264 also video whose pictures have no field order of their own
>   (progressive video at the disc's frame rate, stills), are coded bottom field first, as Encore codes them (on PAL,
>   top field first). So are the fields made from progressive video of another frame rate (59.94p, film) and from
>   interlaced video of another frame rate (50i), in H.264 and MPEG-2. Interlaced video at the disc's frame rate keeps
>   its own order.
> - On a DVD, NTSC and PAL, the fields made from progressive video of another frame rate (59.94p, 50p, 25p on NTSC) are
>   coded bottom field first, as Encore codes them; those made from interlaced video of another frame rate stay top
>   field first.
> - 1080i Blu-ray can accept video directly without conversion if conditions are met (see "H.264 for Direct Inclusion in
>   HD Blu-ray" below).
> - Progressive video of about twice the disc's frame rate (59.94p or 50p footage from a camera or a phone) gives each of
>   the disc's two fields a frame of its own, so no frame is left out (on a DVD and on a 1080i or SD Blu-ray; not on a
>   film DVD).
> - Recordings of phones, webcams, browsers and some screen recorders note when each picture arrived, a few milliseconds
>   early or late. They are shown at an even rate, so no picture is left out for its neighbor. A recording whose frame rate
>   really changes keeps its own times.
> - Film (23.976 or 24) and other progressive video whose frames do not fill a whole number of the disc's (25p on an NTSC
>   disc, 29.97p on a PAL one) is also given to the disc's fields, each showing the frame of its own time. Film is shown
>   for three fields and two in turn (3:2 pull-down) on a 1080i 59.94 or NTSC SD Blu-ray and as the background of a
>   moving menu; on a PAL disc for two fields, and once every half second for three. (A film DVD holds the film's own
>   frames, and the player shows them by 3:2 pull-down.) Progressive video of the disc's own frame rate stays whole
>   frames.
> - Film inside a file of more pictures a second (24p or 25p saved at 50, 59.94 or 60) is told by its pictures, each there
>   two or three times in a row. On a disc of another frame rate than the file's (a 1080p 23.976 or 24 Blu-ray, a PAL
>   disc) and in a moving menu, behind it and in its buttons, the film's own frames are shown one after the other (25p video loses one
>   a second at 24). Where every picture of the file is another one, as where titles scroll over the film, the picture of
>   each moment is shown. The same goes for film in the fields of interlaced video (24p or 25p in 59.94i): each frame of the
>   film is put together of its two fields, with all its lines. The monitor always shows the picture of the moment.
> - Interlaced video of another frame rate than the disc's (50i on an NTSC disc, 59.94i on a PAL one) keeps its motion too:
>   each of the disc's fields shows the moment of the video's field at its own time.
> - Interlaced video made into a format that does not keep fields apart (a progressive Blu-ray, a film DVD), or into
>   another frame rate, keeps the field of each moment; the other field's lines stay where the frames before and after
>   show no motion and are filled in from the kept field where something moves, so no comb-like stripes of two moments
>   appear (720p 59.94 gets each field's motion).

### HDR and Wide-Color Video

Video that phones and cameras record in HDR (HLG, or PQ such as HDR10) or with more colors than a disc has (BT.2020,
Display P3) is converted to the colors of a DVD or Blu-ray; there is nothing to set. The disc, the monitor, thumbnails
and menus show the same colors.

> **Details**
>
> - HLG looks as it does on a screen of ordinary brightness, which is how phones show it when they share it: a white
>   sheet of paper comes out at about 60 percent of the disc's white (154 of 255), and what is above it is for lights,
>   the sky and reflections. Dolby Vision from an iPhone (profile 8.4) is read as HLG.
> - In PQ a white sheet of paper (203 cd/m²) comes out at about 90 percent of the disc's white. Brighter parts are
>   pressed together into what is left, and from 1,000 cd/m² on they are white. Where it is said that the film is brighter
>   than that (its brightest pixel, MaxCLL, or else the peak of the screen it was made on: in an MP4, MOV or MKV file, or in
>   the video itself, where a UHD Blu-ray's transport stream and a file the video alone was copied into have it), more
>   room is made for the bright parts, up to the film's own peak: at 4,000 cd/m² lights and skies between 600 and 2,000
>   keep their shades, and the paper comes out at about 80 percent.
> - In both, colors that a disc cannot hold are made paler until it can. In video of ordinary brightness they become the
>   strongest color the disc has.
> - Interlaced HDR and wide-color video keeps the colors of each of its two fields, without mixing them.
> - Video stored as RGB (FFV1, PNG, QuickTime Animation and so on) has the colors its file says too.
> - HDR photos that give their colors in numbers (PNG, HEIC, AVIF) are converted the same way, so a photo and a video of
>   one scene look alike. Where a PQ photo says how bright it is (cLLI and mDCV in a PNG, clli and mdcv in a HEIC or AVIF
>   file), more room is made for its bright parts up to that light, as for a video. An AVIF photo that gives the numbers of
>   its colors only inside its picture data is read by them. An HDR photo with a gain map, as phones save them, is shown
>   as its ordinary picture.
> - A file that says nothing about its colors is taken as ordinary video. If HDR video looks gray and flat, look whether
>   the program that wrote it left the color information out.

### Video That Cannot Decode Pictures

Video that cannot decode pictures, such as MPEG-4 Part 2 (DivX / Xvid), can still be imported. During timeline playback,
audio plays, and the monitor shows a black screen with the reason, allowing you to place chapter points while listening
to the audio. However, for discs requiring conversion, the project check flags an error: "The picture cannot be decoded,
so the video cannot be converted for this disc." (This is known before starting the build).

A video of which a picture in the middle cannot be decoded (the file may be damaged there) plays on: the picture before it
stays up until the next one that can be decoded, the sound goes on, and the status bar says **Cannot play: ‹reason›** once.
The Monitor, the Project Preview and a motion menu go on to what comes next as they do without it.

A photo on a timeline (a still clip) whose file can no longer be read (damaged or replaced after it was imported) is black
for its time in the Monitor and the Project Preview: the sound of the audio track and the playback go on past it, and the
Monitor's status bar says **Playing the sound only (the picture cannot be decoded): ‹reason›** once.

### Transport Streams (AVCHD, Recorder Recordings)

Interlaced H.264 in `.m2ts` / `.mts` / `.ts` files can also be imported. Length, dimensions, and frame rate are read
from file timestamps and headers, and Dolby Digital audio goes directly onto the disc. Recordings joined into one file,
with `copy /b` for example, play in the order they were joined (those in program streams, `.mpg` / `.vob`, too). Where a
recording was paused, or packets were lost, for up to ten seconds, the last picture stays, without sound, until the recording
goes on. What comes after a longer gap follows at once, as a joined recording does. The timeline, the Monitor, and the
disc are alike.

> **Details**
>
> - Audio (Dolby Digital, LPCM, AAC, MPEG audio) is extracted from the file and placed in the media cache when first
>   needed. It plays in the monitor, and waveforms are displayed. Audio other than Dolby Digital is converted during the
>   build.
> - Pictures appear as described above and can be converted; chapter thumbnails are also generated.
> - An AVCHD camcorder's folder (`PRIVATE/AVCHD`, its playlists `.MPL` files) is not read as a disc by **File ▸ Import ▸
>   Blu-ray…**, which says so: import its recordings, the `.MTS` files in `BDMV/STREAM`, with **File ▸ Import ▸
>   Asset…**. Each is a clip of its own.

### H.264 for Direct Inclusion in HD Blu-ray

H.264 in `.m2ts` / `.ts` / `.mkv` / `.mp4` / `.m4v` / `.mov` files goes onto the disc without re-encoding if it meets
all the following conditions (preserving picture quality and speeding up builds).

- Matches its title's Blu-ray video format (the disc's, or the Blu-ray HD format of the video's own size and rate:
  [16](16-bluray.md#16-making-a-blu-ray-disc)) in size, frame rate, and scanning (1080i 59.94 / 50
  requires interlaced 1920×1080 at 29.97 / 25 fps; 1080p 23.976 / 24 and 720p require progressive). For 1080-line
  formats, camcorder (HDV / AVCHD) 1440×1080 also matches. The frame rate must be exactly that format's (30 fps does not
  match 29.97, nor 60 fps 59.94: it would play 0.1 % fast, so it is converted; 24 fps makes a 24p title of its own).
- High or Main profile, up to Level 4.1, 4:2:0 chroma subsampling at 8 bits, and an average bitrate of 40 Mbps or less
- Its headers (the HRD parameters) ask a player for no larger buffer and no higher bitrate than its level allows, nor than
  a Blu-ray player has (30 Mbit and 40 Mbps), or the video needs no more than a player has (its headers are then written
  anew; see the details under [Pixel Shape](#pixel-shape))
- A decoder keeps no more of its frames than the stream says or its level allows (four at 1080 lines at level 4.0 and
  4.1), at the times its pictures are decoded and shown on the disc. NVIDIA's encoder's exports that refer to B-pictures
  keep a fifth one at 1080 lines (see [H.264 from a Graphics Card's Encoder](#h264-from-a-graphics-cards-encoder))
- The disc's colors (the 16–235 range, and BT.709 for HD; full-range video, HD marked as BT.601, and HDR, BT.2020 or
  Display P3 video is converted) for the entire file.
- The video starts no more than a minute after the sound.
- The video is not marked to be shown turned (as that of a phone held upright is) or mirrored (as that of a phone's
  front camera may be): it is converted, the right way up and the right way round.
- The pictures stay the same size, shape, frame rate, and scanning from start to end (a broadcast can change on the way
  from 16:9 to 4:3). Otherwise the video is converted, each picture in its own shape. A clip trimmed to the part before
  the change goes onto the disc directly.
- For 1080i, the timeline contains only that single clip.

Recordings that start in the middle of a GOP or end in the middle of a picture (a broadcast recording, a file split by
its size) go onto the disc directly too. The first picture that can be shown stays on screen in place of those before it,
and the last one, cut short, is left out. Such recordings joined into one transport stream also go onto the disc directly
when each of them meets these conditions and their pictures have the same size, shape, frame rate, and scanning; their
bitrates and other settings may differ. (Where the pictures of the next recording wait for more others to be shown, the
one before is decoded sooner on the disc, and one without B-pictures then has a decoder keep more frames than it says: it
is converted.) The same goes for files whose video starts up to a second after the sound (an MP4
or MKV cut without conversion, for example).

In a transport stream whose packets say when each picture is decoded otherwise than the stream's own messages (picture
timing SEI) do (NVIDIA's encoder's H.264 written to a TS by ffmpeg says one or two frames sooner), the pictures go
onto the disc decoded when the messages say (shown when they were, and as they are). When the messages cannot be met (they
say other times for some pictures than for others, or a picture would then be decoded after it is shown), the video goes
onto the disc with its messages written anew to say the disc's times, as for video asking for too large a buffer (at
level 4.0 and 4.1, when a player's buffer holds its pictures), and is converted otherwise.

An MP4 or MOV cut without conversion in the middle of a GOP (with `ffmpeg -ss … -c copy`, for example) hides the pictures
before the cut. Only the pictures from the cut to the start of the next GOP are converted, and the rest goes onto the disc
directly. In an MP4, MOV or MKV whose video starts more than a second (and up to a minute) after the sound, only the frames
before its first picture are converted (they show that picture, as a conversion of the whole file does), and all its own
pictures go onto the disc directly after them. With **Keep source video** on, the build refuses such files.

Such clips go onto the disc directly even if trimmed. In and out points snap to the nearest start of a GOP (out points
to the end of the file too), and the file's own audio is cut to the same range. In front of a GOP that shows B-pictures
before its I-picture (open GOP), the out point is on the first of those, a few frames before the GOP's in point. Beside
another clip of the same file, a point also snaps to where that clip is cut: the two go onto the disc in one piece, with
every picture around the cut.

> **More detail**
>
> - A timeline's clips lie on 29.97 frames a second (25 on PAL), whatever frames its times are written in
>   ([6.1](06-timelines.md#61-creation)), so a clip of 23.976p, 24p or 59.94p video can end a little less
>   than a picture from its end on the timeline. For the clip behind it to start where the timeline has it, such a clip
>   gets one more picture, or its last one is left out. Only that picture, or the last GOP, is converted for this (all of a
>   short clip that is a single GOP). With **Keep source video** on, nothing is converted: a last picture is left out only
>   where that needs no converting, and otherwise the clips keep their own lengths, with the sound, the chapters and the
>   subtitles where their pictures are

### H.264 from a Graphics Card's Encoder

H.264 exported with a graphics card's encoder goes onto a Blu-ray directly when it meets the conditions above. Two of them
are often missed:

- B-pictures that other pictures refer to. NVIDIA's encoder makes them by default when it uses B-pictures, and at 1080
  lines a decoder then keeps five of its frames, one more than a player has room for: DiscCraft converts such video
  (Encore converts every export of that encoder). Turn it off (`-b_ref_mode disabled` in ffmpeg), or use no B-pictures.
- The GOP: a second at the most (24 frames at 23.976 frames a second; two seconds at 15 Mbps or less). Encoders' default
  is far longer (ffmpeg's is 250 frames): such video goes onto the disc, but chapters and jumps can only go to the start
  of a GOP, and the project check tells of it.

This export with ffmpeg and NVIDIA's encoder goes onto a 1080p 23.976 Blu-ray directly, and DiscCraft's check of the
built disc's streams (`check-disc --streams`, [Command Line](20-command-line.md)) finds no error in it (`input.mov` stands
for your file):

```
ffmpeg -i input.mov -c:v h264_nvenc -profile:v high -level 4.1 -pix_fmt yuv420p -rc vbr -b:v 15M -maxrate 30M -bufsize 30M -bf 3 -b_ref_mode disabled -g 24 -slices 4 -c:a ac3 -b:a 448k output.m2ts
```

`-maxrate 30M -bufsize 30M` keeps the buffer within a Blu-ray player's; `-g 24` is a second at 23.976 (use 25 at 25,
30 at 29.97); `-slices 4` gives each picture the four slices a Blu-ray's video has at level 4.1. DiscCraft sends such
video no faster than a player passes it on from the packets (1.2 times the rate the video says, 36 Mbps here; ITU-T
H.222.0 2.14.3.1), and the check finds nothing to warn of. Where sending it so would bring a clip's pictures in late,
or before the player has room for them, the clip is sent as before, and the check then warns of the transport buffer at
its start, as it does for Encore's discs.

### HD MPEG-2 for Direct Inclusion in HD Blu-ray

MPEG-2 from HDV camcorders (1440×1080i) or broadcast recordings (1920×1080i, 1440×1080i, 1280×720p) also goes onto the
disc without re-encoding if conditions are met.

- Files: Transport stream (`.m2ts` / `.mts` / `.m2t` / `.ts`), program stream (`.mpg` / `.vob`), elementary stream
  (`.m2v`; read directly from the file, with only a small index in the cache).
- Matches the disc's Blu-ray video settings for size, frame rate, and scanning.
- Main profile at High or High-1440 level, 40 Mbps or less (whether frame pictures or broadcast recordings made of two
  field pictures per frame).
- The pictures stay the same size, shape, frame rate, and scanning over the part that plays (as with H.264, above).
- No GOP in the file is longer than a second, or 30 frames at 1080i 25 (see the details under [Pixel Shape](#pixel-shape)).
- Its sequence header asks a player for no larger buffer than its level allows: 7.34 Mbit at High-1440 level, 9.78 Mbit at
  High level (see the details under [Pixel Shape](#pixel-shape)).

> **Details**
>
> - Trimming works in GOP units (timeline trims snap to GOPs).
> - Recordings that start in the middle of a GOP (a broadcast recording, a file split by its size) go onto the disc
>   directly too. The first picture that can be shown stays on screen in place of those before it. The same goes for
>   recordings that end in the middle of a picture, which is left out, and for recordings joined into one file when each
>   meets the conditions and their pictures have the same size, shape, frame rate, and scanning.
> - In a title whose clips say different maximum bitrates, the headers of all of them say the highest one on the disc, as
>   one stream has to (with **Keep source video** on as well). Only those numbers in the headers change: the pictures go
>   onto the disc bit for bit
> - On 1080i discs, 1920 x 1080 clips go onto the disc directly even when placed alongside other clips in the title.
> - HDV 1440 x 1080 clips go onto the disc directly if they outnumber the 1920 x 1080 direct-inclusion clips in the
>   title. That title is created at 1440 x 1080 (displayed as 16:9), and gaps with other clips are encoded at that size
>   (4:3 clips have black bars on the sides). Otherwise, HDV clips are encoded at 1920.

For matching files, the conversion status in the Project panel becomes **Don't Transcode**, and the size estimate uses
the file size. Audio handling remains as before (anything other than AC-3 and WAV is converted to Dolby Digital).
Non-matching files are transcoded. The reason appears when hovering over the asset's **Blu-ray Transcode Status** in the
Properties panel (e.g., "H.264 level is 5.1 (Blu-ray supports up to 4.1)", "Not H.264" for HEVC, differences in
size/frame rate/scanning, or average bitrate over 40 Mbps).

## 5.2 Supported Files

An asset's type comes from the first bytes of its file: a file with a wrong extension or none (an MP4 named `.dat`, for
example) is imported as what it is when its format is one DiscCraft reads (the video, audio and image formats below).
When the contents do not tell (subtitles, Craft documents, raw AC-3 or DTS streams, a file that is not found), the
extension decides. An MP4, MOV, 3GP, MKV, WebM, AVI, transport stream (`.ts`, `.m2ts`) or program stream (`.mpg`,
`.vob`) with sound and no picture ("audio only" downloads, voice recordings, radio recorded from television or by a DVD
recorder) is an audio file. One with Dolby TrueHD alone
cannot be imported, as a `.thd` file cannot. Of a transport stream that holds several programs (a whole channel recorded
at once, or one with a small picture for telephones beside the main one), DiscCraft uses the program with the largest
picture, of equal ones the first with sound, and the status bar says how many there are. Its sound and subtitles are those
of that program. Where a recording's program moves its streams on the way (a recorder may write another program table
across a change of program), its pictures end there, and the sound of the moved streams, which comes after them, gets no
audio track on a timeline made of it. Where only the sound moves and the pictures go on, the sound before the move and
the sound after it are imported as one sound: a timeline made of it has one audio track, heard before the move and after it
(Encore keeps the sound before the move and is silent after it). Where its form changes, as stereo after 5.1, all of it is
in the channels of the one with more (the stereo comes out of the front left and right), and Dolby Digital goes on the disc
as it is when both are of one form, converted when they are not. Two sounds that move together, as two languages, and two
sounds from the start are never joined. A project made with an earlier version stays as it was when it is opened (its
timeline has two audio tracks, each silent for the rest of the title). On the command line, `asset.probe` names the streams
heard as one in `joinedStreams` (`[[0, 1]]`: stream 1 goes on from stream 0).

| Type | Extensions |
|---|---|
| Video | mp4, mov, qt, m4v, f4v, flv, avi, mkv, webm, mxf, m2v, mpv, m1v, mpg, mpeg, mpe, m2p, vob, vro, mod, m2ts, mts, m2t, ts, tod, dv, dif, ogv, 3gp, 3g2 |
| Audio | wav, ac3, eac3, ec3, dts, dtshd, dtsma, mp3, aac, m4a, m4b, mka, mp2, mpa, ogg, oga, opus, flac, aif, aiff, aifc, caf, w64, au, snd |
| Image | png, jpg, jpeg, jpe, bmp, tif, tiff, heic, heif, hif, avif, webp, gif, tga, psd, psb, pcraft, svg |
| Subtitle | srt, vtt, txt, ass, ssa, scc, mcc, stl, ttml, dfxp, smi, sami, idx (VobSub), sup (PGS) |
| Menu Design | psd, pcraft |
| Craft Documents | `.scraft` (SoundCraft session → audio), `.ecproj` (EffectCraft project → video), `.fcproj` (FilmCraft sequence → timeline) |

### Audio

WAV files at 16-bit / 48 kHz go in directly as LPCM; others (such as 44.1 kHz) are converted before inclusion. Sound
not at 48 kHz is brought to 48 kHz by a conversion that keeps the treble (band-limited interpolation). Converted sound
with five to eight channels stays 5.1: Dolby Digital 3/2 with LFE at 448 kbit/s (5.0 gets a silent LFE; the side and
back surrounds of 7.1 go into the two surrounds at −3 dB each, and the back center of 6.1 into both at −3 dB). Other
converted sound becomes stereo at 192 kbit/s. Menu and slideshow sound stays stereo, with the surrounds mixed into their
sides too (the center and the surrounds at −3 dB; the LFE is left out). The channels go to the speakers the file names
(the channel mask of a WAV or a FLAC, the channel layout of a MOV, for example), else to the usual ones for their number. A recording whose sound
changes on the way (from stereo to 5.1, for example) has the channels of its largest part, silent where they are not
used. Sound that an older version converted to stereo
stays stereo until **Revert to Original** (**File ▸ Transcode**) lets the next build convert it again.

> **Details**
>
> - DVD: 24-bit and 96 kHz WAV files also go in directly as LPCM (96 kHz / 24-bit is limited to stereo. This uses 4.6
>   Mbps, reducing the video bitrate accordingly. If combined with direct-inclusion video exceeds the limit, the project
>   check notifies you). 20-bit WAV files are included as 24-bit. Some numbers of channels take more of the disc than
>   their bit rate says: five as much as 5.1, seven or eight nearly all that a DVD carries (0.2 Mbps are left for the
>   video). Use a 5.1 or a Dolby Digital file instead.
> - Blu-ray: WAV files at 16, 20, or 24 bits and 48, 96, or 192 kHz go in directly as LPCM up to 8 channels / 27.648
>   Mbps (24-bit / 192 kHz is limited to 5.1). Speaker placements include mono, stereo, front left/right plus center or
>   surround (one rear center, or rear/side left/right), 5.1, 7.0, and 7.1. Placements a Blu-ray has no layout for, such
>   as 2.1, 3.1 and 4.1, go on the 5.1 layout (missing speakers silent, a single surround in both surrounds 3 dB down),
>   and 6.1 (also 7 channels without specified placement) on the 7.1 layout (the back center in both back speakers 3 dB
>   down). Larger audio reduces the peak video bitrate (stream limit is 48 Mbps).
> - On PAL DVDs, 48 kHz MPEG-1 Layer II (`.mp2`, `.mpa`) also goes in directly. On NTSC DVDs and Blu-rays, it is
>   converted (NTSC players may not support MPEG audio).
> - On a DVD, LPCM of more than 2.3 Mbps (96 kHz, 24 bits, or more than two channels) and MPEG audio are sent to the
>   player only as fast as its memory for sound takes them, so up to 0.13 s of the sound of a chapter's end could come
>   with the next chapter on the disc. That sound is put in the chapter, when the pictures after it leave time for that:
>   the next chapter starts with its own sound for a player that starts there (from a chapter menu's button or the
>   remote's chapter keys), and the chapter's end is all heard where the disc goes elsewhere from it (the next item of a
>   chapter playlist, the chapter's end action, a parental version's other chapter). Where they do not (busy video at
>   the highest bit rate, MPEG audio of 384 kbit/s beside most video), it comes with the next chapter, as before: a
>   player that starts at the next chapter may play it first, and one that goes elsewhere does not play it.
> - The other sound of a DVD (Dolby Digital, DTS, LPCM of up to 2.3 Mbps) goes on the disc 0.2 s before it is heard.
>   Where the disc may go elsewhere from a chapter, the sound heard to the chapter's end is put in the chapter too, with
>   the frame heard on both sides of its end, and the next chapter's sound starts with a whole frame (a player that
>   comes into the next chapter from elsewhere starts its sound up to a frame late: up to 32 ms in Dolby Digital).
>   Where the next chapter's first picture leaves no time for that (one of about 200 KB or more), the sound of the
>   chapter's last picture comes with the next chapter, as before.
> - The sound of old digital cameras, voice recorders and telephone recordings (G.711 µ-law and A-law, IMA and Microsoft
>   ADPCM) is read too, in a WAV file or as the sound of an AVI, MOV or MKV video. So is a WAV file that holds MP3 or
>   Dolby Digital.
> - A CAF file (sound from a Mac or an iPhone) can be PCM, AAC, MP3, Apple Lossless, G.711 or IMA ADPCM. Apple Lossless
>   and FLAC are read at 96 or 192 kHz too, in an MP4, M4A or MKV file.
> - A long sound file is not read into memory when it is opened: the part being played is decoded a little at a time.

On Blu-ray, a whole standalone FLAC track with a compatible 48, 96 or 192 kHz layout is decoded to LPCM without
resampling or downmixing. This covers 16- and 24-bit PCM output and layouts such as 5.1 and 7.1, within the
Blu-ray bitrate and RIFF WAV size limits. Other FLAC tracks (including tracks inside a video or edited tracks) use
the usual audio conversion. To have the build stop instead of converting a FLAC file on a timeline's audio track to
Dolby Digital, turn on **Require LPCM for FLAC** in the Disc panel ([16](16-bluray.md#require-lpcm-for-flac)). It does
not cover the sound of slideshows and menus.

When a video file contains multiple audio streams (such as a bilingual MKV), the timeline created from that file gets an
audio track for each stream (up to 8: the streams past the eighth get no track, and the status bar names them, as
`soundStreamsLeftOut` of the command's answer does). See [6.4](06-timelines.md#64-tracks) for how to choose which
stream each track uses. If the file specifies stream languages (MKV Language, MP4 / MOV per-track language, TS / M2TS
language descriptors), the tracks adopt those languages and are included on the disc with them. For files where all
streams are English or no language is specified, they are treated as default values and no language tag is applied
(tracks use the disc's language).

### Camcorder DV

DV is read using DiscCraft's own decoder. Supported formats include AVI captured to a PC (Type 1 / 2), raw `.dv` /
`.dif`, QuickTime (`.mov`; exported from iMovie or Final Cut), Matroska (`.mkv`), and MXF (`.mxf`; P2 cards and the like).

> **Details**
>
> - Supported formats: NTSC (4:1:1), PAL (4:2:0), DVCPRO PAL (4:1:1), DVCPRO50 (4:2:2, 50 Mb/s). Aspect ratios 4:3 and
>   16:9. DVCPRO HD (100 Mb/s) is read too, as 1080/60i, 1080/50i, 720/60p and 720/50p: its horizontally squeezed
>   picture (1280 × 1080, 1440 × 1080, 960 × 720) is shown 16:9, scaled down for a DVD and kept HD on a Blu-ray.
> - For discs, conversion preserves the field order, read from the DV frames' own flag (usually bottom-field-first;
>   a top-field-first or progressive flag is followed).
> - Audio: Type 2 AVI uses its PCM stream. Audio within DV frames (Type 1 AVI, raw DV files) reads 16-bit (48, 44.1, 32
>   kHz) and 12-bit / 32 kHz. The second 12-bit audio channel (for dubbing), if recorded, becomes the file's second
>   audio stream. For DVCPRO50, CH3 / CH4 is the second stream. For DVCPRO HD, the pairs CH1 / CH2 to CH7 / CH8 are
>   the first to fourth streams.

### Photos and Images

Photos are shown in the colors their files say. An iPhone's photos (Display P3), those of a camera set to Adobe RGB and
pictures saved by Photoshop are converted so that they look the same in the disc's video, and they have the same colors
in slideshows and in menus.

> **Details**
>
> - Color profiles (ICC) are read from JPEG, PNG, TIFF, WebP, HEIC and AVIF files and from RGB Photoshop documents
>   (PSD). A camera's JPEG that has no profile and says Adobe RGB only in its Exif data is read as Adobe RGB too.
>   A PNG that notes its gamma, its primaries or a video's color codes in numbers is shown as web browsers show it; one
>   in HDR is shown as HDR video is.
> - CMYK pictures for print are converted by their profile; without one, they are taken as print on coated paper.
> - Photos taken with the camera held upright are shown upright (the Exif orientation of a JPEG or a PNG, the rotation of
>   a HEIC).
> - Panoramas and large scans can be used as they are: JPEG, PNG, TIFF and GIF files of up to 65,535 pixels each way and
>   640 megapixels, WebP of up to 80 megapixels (a larger one is refused before it is read, with its size in the
>   message), other pictures of up to 200 megapixels (a HEIC or AVIF picture made of tiles, as phones and cameras write
>   large ones, of up to 4,096 tiles: one of more is refused before it is read, with their number in the message, and so
>   is one whose headers are of more than 16,384 boxes, which could hide them), and
>   Photoshop and PhotoCraft documents of up to 8,192 pixels each way. A photo of 24 megapixels or more is made smaller while it is read, if that leaves more pixels than the disc shows.
> - HEIC files (`.heic`, `.heif`, `.hif`) are read as smartphones write them. The 4:2:2 `.hif` files of some cameras and
>   files that hold a burst of pictures cannot be read: export them as JPEG and import those.
> - The first picture of a GIF is used as an image. A damaged GIF whose data is short of its size shows the rows its data
>   holds, the rest transparent.

### Other Files

- MPEG-1 / MPEG-2 video inside AVI files (written by capture cards or conversion software) is read along with the AVI
  audio and converted for the disc.
- Video stored without loss in an older format is read too: QuickTime Animation in a `.mov`, HuffYUV, UT Video (8-bit)
  and FFV1 in an `.avi`, `.mkv` or `.mov`.
- Motion JPEG, as older digital cameras record it, is read in a `.mov`, `.avi`, `.mkv` or `.mp4`. At 1080p
  the monitor may leave pictures out while the computer is busy.
- Flash Video (`.flv`) is read when its video is H.264, HEVC, AV1 or VP9 and its sound is AAC, MP3, Opus, Dolby Digital
  (AC-3), Dolby Digital Plus (E-AC-3) or FLAC, as OBS and other recorders write it (HEVC, AV1 and the other newer ones in
  the "Enhanced RTMP" form of the recorders since 2023). Of a recording with several video or sound tracks, the first
  of each is used. A file with the older videos of the format (Sorenson H.263, On2 VP6, Screen Video) or with VP8 or VVC
  cannot be read: convert it in another application first. Of one with other sound (Nellymoser, Speex, AC-4), the picture
  alone is used, and the status bar names the sound that is left out.
- SVG is drawn at the display size, so it does not blur.
- Subtitle text supports UTF-8 / UTF-16 / Shift_JIS, and the older encodings of other languages (Windows-1252, GBK and
  so on), which are recognized from the text.
- If an EffectCraft project (`.ecproj`) has multiple compositions, choose the one to use in the asset's **Composition**
  property (if none is chosen, the composition open in EffectCraft is used). Importing the same file again allows using
  different compositions for each asset.
- DTS sound goes directly onto DVD and Blu-ray audio tracks without decoding (48 kHz, up to 1509.75 kbps; of DTS-HD,
  its core): that of DTS files (`.dts`, `.dtshd`, `.dtsma`) and that in a video (MKV, MP4, MOV, MPEG program and
  transport streams). It does not play in the monitor or preview.
- Dolby Digital (AC-3) in a video (MKV, MP4, MOV, AVI, `.mpg`, `.vob`, `.ts`, `.m2ts`) goes onto the audio tracks as it is
  too, in each of its languages: at 48 kHz and up to 448 kbps on a DVD, 640 kbps on a Blu-ray. Faster sound and Dolby
  Digital Plus are converted. (On a DVD, choose **PCM** for the asset's sound to have it converted to PCM.)
- Dolby Digital whose form changes on the way (its channels, its bit rate or its sampling frequency: a broadcast's stereo,
  then 5.1 for a film, then stereo again) goes on the disc as it is where a title plays a part of it of one form (a clip
  trimmed to that part, or clips of one form with the other between them), and is converted into one form otherwise: all of
  it in the channels of the part with the most (the stereo comes out of the front left and right), at 448 kbps for 5.1 and
  192 for stereo, or at the rate of the asset's transcode setting, or to PCM. A part that starts or ends within 0.1 seconds
  of a change is converted too. Hover over the asset's **DVD Transcode Status** (on a Blu-ray, **Blu-ray Transcode Status**)
  to see where it changes: **Its Dolby Digital changes from ‹form› to ‹form› at ‹time› of the file: it is converted into one
  form for the disc**, each form as **‹2.0› channels at ‹384› kbit/s and ‹48› kHz**; it says so also where the status says
  **Don't Transcode** (which is of the pictures). An AC-3 file whose frames change so is converted whole, and its status says
  **Untranscoded**. Sound that is at 44.1 kHz (or 32 kHz) on the way is converted as well, each part from its own rate to
  48 kHz at its time
- Dolby Digital with damaged places in it (a recording made where the reception was bad, a file read back from a damaged
  disk: bytes that are wrong or lost) goes on the disc as it is, with silent frames of its form in those places, as many as
  it takes to hold them, so what follows stays in step: in a video, where frames are missing and a frame whose checksums
  (CRCs) are wrong; in an AC-3 file, bytes that are no frame and a frame whose checksums are wrong (bytes after its last whole frame, as at an end cut off in
  the middle of a frame, are left out). A frame whose checksums alone are wrong is made silent only while such frames are
  few and short (one in 20 of the file's, 8 one after the other): a file whose frames all have wrong checksums, as some
  programs write them though the sound is right, goes on as it is. The project check warns where a title plays a damaged
  place of a video or an AC-3 file ([12.1](12-check.md#121-problems-and-what-to-do)); a frame of a video whose checksums alone
  are wrong is not told of. An AC-3 file whose start is cut off in the middle of a frame cannot be read
- LPCM in a video (a camera's MOV, an AVCHD recording or a Blu-ray's `.m2ts`, a DVD's `.vob`) is converted to Dolby
  Digital like other sound: only WAV files go onto the disc as LPCM.
- A DVD's `.vob` brings its pictures and sound: its subtitles (subpictures), chapters, languages and menus do not come
  with it. A disc image (`.iso`) and a disc's navigation files (`.IFO`, `.BUP`, `.mpls`, `.clpi`, `.bdmv`, and an AVCHD
  camcorder's `.MPL`, `.CPI`, `.BDM`) are not imported: the message says what reads the disc.
- A WAV can hold DTS or Dolby Digital in place of plain sound (a DTS music CD read into the computer, a recorded S/PDIF
  output), which other players play as noise. It is recognized: the DTS goes onto the disc as it is, and the Dolby
  Digital as it is or converted. A DTS music CD has 44.1 kHz, which neither a DVD nor a Blu-ray takes: the project check
  says so.
- DiscCraft cannot decode DTS, Dolby TrueHD and MLP. DTS can therefore not be the sound of a menu or a slideshow, nor be
  converted to Dolby Digital, and `.thd` and `.mlp` files cannot be imported. A timeline made from a video gets a track
  for each of its sound tracks but those in Dolby TrueHD and those in DTS that cannot go on a disc as it is, which the
  status bar names. The Dolby TrueHD of an `.m2ts` or `.ts` copied out of a Blu-ray carries the same sound in Dolby
  Digital: the timeline gets that one. A video with no other sound than such makes a silent title, which the project
  check names: an old telephone's `.3gp`, for example, whose sound is AMR.
- SD ProRes whose frames leave the color matrix unsaid (as ffmpeg writes it by default) is read as BT.601, as its file
  description says.
- A file cut short (a copy or a download that stopped, a recording that stopped) opens as long as what it holds: a
  Matroska file (sound alone too), an MP4 or MOV (to the last picture it holds; a fragmented one too, even when it is
  cut inside a fragment), an AVI (up to its last whole frame), a FLAC file, and a transport or program stream (up to
  its last whole picture).
- The sound of a program stream (`.mpg`, `.vob`) or a QuickTime movie (`.mov`) that goes on for a second or more after
  its last picture is used to its end, as in Encore: the file's **Duration** in the Project panel is its sound's, and its
  audio clips are as long as the sound, and so are a QuickTime movie's video clips, its last picture held
  ([6.1](06-timelines.md#61-creation)). The sound of other files (MP4, AVI, MKV, a transport stream) ends with their last
  picture, as in Encore, and so does sound that goes on for less than a second.

## 5.3 About Assets

### List and Conversion

- The Project panel rows show dimensions, frame rate, length, and whether conversion is needed.
- Assets that do not match standards are automatically converted during the build. Audio becomes Dolby Digital (AC-3) at
  192 kbps (448 kbps for 5.1); video bitrate is determined by capacity (default up to 9.8 Mbps). When the pictures around
  a cut between the clips of a DVD timeline are too large to be read in time with the sound, the build converts those
  pictures (a second or so around the cut) once more, a little smaller.
- MPEG-2 video already compatible with DVD is not transcoded. For HD Blu-ray, DVD-specific conversions do not run.
- The asset sheet of the Properties panel shows **Location**, **Media category** (video, audio, image and so on), **Format**, **Last modified** (the file's date), **DVD Transcode** and **DVD Transcode Status** (whether it needs converting, and whether that is done; hover over it to see why an MPEG-2 made for a DVD does), and **Blu-ray Transcode** and **Blu-ray Transcode Status** (a saved project keeps its transcodes for both kinds of disc, so the kind the disc is not now says "Transcoded" too while they are there). When its sound goes onto a DVD as something other than Dolby Digital, **DVD Transcode Audio** shows that too (changed in [Transcode Settings](#transcode-settings))

> **Details**
>
> - Direct-use MPEG-2: Elementary stream (`.m2v`), program stream (`.mpg` / `.vob`) and transport stream (`.ts` and the
>   like) with combined video and audio (AC-3 audio also goes in directly), and video at 704×480, 352×480, or 352×240
>   (PAL: 576 / 288 lines).
> - The **Field type** in video properties is one of **No Fields (Progressive Scan)**, **Upper Field First** and
>   **Lower Field First**, as in Encore. It is read from the headers of the video itself for MPEG-2, H.264, DV,
>   ProRes and FFV1 (and HEVC, where they say), and from those of the file (MOV, MP4, MKV, MXF or AVI) for the others,
>   such as DNxHD, UT Video, HuffYUV and uncompressed video. A DNxHD `.mov` does not always say it there: such a file is taken for
>   progressive video. Where an H.264 file's own headers contradict each other about the order, its moving pictures decide.

### Editing and Replacing

- **Edit ▸ Edit Original** (Ctrl+E): Opens the asset in the application that created it (images in PhotoCraft, audio in
  SoundCraft, video in FilmCraft or EffectCraft); with a still clip chosen in the Timeline Viewer, its picture. It
  reloads automatically upon saving.
- Right-click in the Project panel and choose **Replace Asset…**: Specify the location for offline assets. If you moved
  or renamed a whole folder, show it one file: it also finds the others that stood beside it in the same arrangement
  (other assets, subtitle pictures, located transcoded files, the ROM content folder, the disc label). Files still in
  their old place are left alone. The file shown must be of the asset's kind (a video for a video, a sound for a sound,
  a picture for a picture); another kind is refused and the asset stays as it was. As in Encore, an asset still named
  after its file takes the name of the file shown (its timelines, slideshows and slides keep theirs), and one you
  renamed keeps its name. A file of another length leaves the timelines as they were, as in Encore: each clip of the
  asset keeps its place, its In point and its length, and what comes after it (the next video clips, the audio clips,
  the chapters, the subtitles) stays where it is. Where a shorter file ends, its clip plays black and silence up to the
  next clip, and **Shorter File** names the timelines with chapters now on that black, and those with clips that have
  nothing left to play (their In point is past the new end: the project check names such a clip and it stops the build,
  so undo, or show another file). A timeline's last video clip keeps its length too: the title goes on in black to where
  the clip ended, and the clip reaches to the end of that black in the Timeline Viewer (dark, with lines across it; drag
  the clip's out edge in to take the black off, 6.3). A shorter sound keeps the length of a title it made longer than
  its video, or of a timeline of sound alone, the same way: its audio clip reaches to where it ended, the black after
  its sound drawn so on the clip, and the black goes and moves with the clip (6.3). Of a longer file, the clip plays as
  much as it did (one that had nothing left to play plays again where it was, up to the next clip), and the status bar
  says that the rest of it is not used. The last clip and a sound that a shorter file left so play the file they had
  whole again; a clip with another after it plays as much as the shorter file did, and black after it (**Edit ▸ Undo**
  gives it back). **Edit ▸ Undo** puts it all back at once. A sound with another number of channels is taken too (Encore
  refuses it). **Show in Explorer** is also available.
- Files that go while the project is open (a USB stick pulled out, a network drive gone, a folder moved) turn offline by
  themselves, and back once they are there again. DiscCraft looks when its window comes to the front, and every five
  seconds while one is missing or another program has it open.
- A file saved again in another application while the project is open (a photo made brighter, a menu's PSD, a film exported
  once more) is read again when DiscCraft's window comes to the front: the menus, slides and thumbnails show the new one,
  and it goes onto the disc. Edit Original is not needed for that.
- Assets in use cannot be deleted. Removing them from items resets links to those items to unset.

### Pre-converting

Use **Transcode Now** (right-click or **File ▸ Transcode**) to complete conversion for an asset before the build.
Conversion runs in the background, allowing you to continue editing. When finished, the conversion status becomes
**Transcoded**, and the build uses that conversion.

> **Details**
>
> - Conversions are kept in `<Project Name>.cache` beside a saved project, or in the output location specified in the
>   Build panel for a project not saved yet ([14.6](14-build.md#146-about-output)). Transcode Now cannot be selected for
>   assets that do not need conversion or those with undecodable pictures.
> - **Revert to Original**: Discards completed conversions and returns status to **Untranscoded** (recreated by the next
>   build or Transcode Now).
> - A Blu-ray's video in the cache that the next build converts again reads **Untranscoded**, and Transcode Now converts
>   it again as the build does: video that came out larger than its bitrate and was kept so, the cache's drive having no
>   room to convert it again, once the drive has the room (and such video that an earlier version left in the cache;
>   [Chapter 16](16-bluray.md#16-making-a-blu-ray-disc)). The status is worked out again after an edit or a build, not
>   when room is made on the drive. The room a build asks for before it begins counts none of it: it is converted again
>   only where the drive has the room, in place of the larger copy.
> - A video that the titles play otherwise, so that the build converts it more than once (one title at 4:3 and another at
>   16:9, or a clip of a timeline of several whose first video has a bitrate of its own, at that rate), reads
>   **Transcoded** once each of its conversions is made; Transcode Now makes each, Revert to Original takes away each,
>   and the room a build asks for counts each that is not made yet. A clip that two titles of a Blu-ray encode into two
>   streams (in SD as H.264 at 4:3 and 16:9, in HD at a peak rate of each title's own) is counted in that room twice
>   too.
> - **File ▸ Transcode ▸ Transcode All**: Pre-completes all conversions required for the project's build.
> - **File ▸ Render ▸ Project / Motion Menu / Slideshow**: Pre-creates images for each in the build cache. A motion
>   menu is made again only when what its video is made of changes (its pictures, how many there are, or how they are
>   coded for the disc); after another change to the project, the next build or render draws its pictures and takes
>   the one made of them before. HD Blu-ray motion menus are created at that HD size.
> - **File ▸ Locate Transcoded File ▸ DVD… / Blu-ray…** (also available via right-click on video): Links files converted
>   by other software to the video. Select the video (MPEG-2 like `.m2v` for DVD) and then audio (`.ac3`, `.wav`, etc.;
>   cancel if none). Builds of that type use these files instead of the original assets, so the originals are not
>   needed. Use **Revert to Original** to unlink. Linked files are found again even if the project is moved.

**Window ▸ Progress** (F10) shows what is being transcoded and its progress, a list of files still to be transcoded, and
media loading in the background. Use **Stop** to halt conversion. Completed conversions remain; partial ones are
recreated next time.

> **Details**
>
> - Stopping occurs at the next picture boundary. Audio conversion stops at segment boundaries.
> - Builds can finish between other steps: during title multiplexing (next VOBU for DVD, next unit for Blu-ray), between
>   ROM content files, and before or during image writing (partial images are deleted).

### Transcode Settings

Right-click a video and choose **Transcode Settings…** to define how that video is converted. The dialog shows **DVD
Transcode** and **Blu-ray Transcode** quality presets on the left, **OK** / **Cancel** buttons and two picture creation
checkboxes on the right. You can also select these in the **DVD Transcode** / **Blu-ray Transcode** fields in the
Properties panel.

![Transcode Settings dialog](../images/en/assets/transcode-settings.png)

![Video asset properties](../images/en/assets/properties-asset.png)

Presets of your own are made in **File ▸ Transcode ▸ Edit Quality Presets…** (in the details below).

![Edit Quality Presets dialog](../images/en/assets/quality-presets.png)

> **Details**
>
> - For HD Blu-ray, you can choose the format for this video's title using **Codec**, **Dimensions**, and **Frame
>   Rate**, which may differ from the project format (e.g., 720p59.94 video on a 1080p23.976 disc). Any format can use
>   either MPEG-2 or H.264. **Fields** are determined by the format, and the quality preset list updates for that format
>   and codec.
> - **Use Project Settings**: Returns to the project's codec and automatic rate, and to the format the project gives the
>   video, which is shown: the nearest to its size and frame rate, so it can be another than the project's own, SD for SD
>   video on an HD Blu-ray too ([The format of each title](16-bluray.md#the-format-of-each-title)). To enlarge SD video
>   to HD, choose an HD size in **Dimensions**. Videos that go directly into the selected format show **Don't Transcode**.
>   For SD Blu-ray, a video's format is not chosen here, so this is grayed out: titles take the format nearest their
>   video from the project's (chosen in Project Settings opened via **Transcode Defaults…** on the right).
> - **Use Maximum Render Quality**: Resizes with a sharp filter (Lanczos). When shrinking, thin lines and fine patterns
>   do not flicker and the picture stays crisp (an interlaced video whose height changes is first made into pictures at
>   its fields' moments, as under "Interlaced Video" above). When enlarging, it
>   interpolates with the same filter. On unless you
>   turn it off (unlike Encore, where it is off): HD video made into a DVD comes out much clearer, for a few percent more
>   time.
> - **Use Frame Blending**: When the disc frame rate differs from the video (e.g., 24 fps video on a 29.97 DVD), blends
>   pictures falling between two frames (with interlaced video, between two fields) based on proximity to each.
> - **Use Maximum Render Quality** starts checked and **Use Frame Blending** unchecked; changing them requires
>   recreating the conversion. They appear grayed out in
>   the Properties panel.
> - The **Blu-ray Transcode** list in the Properties panel shows all options (Blu-ray presets for both codecs, DVD
>   presets, SD items, **Automatic: ‹format›** for each format/codec, and finally **Automatic**). Items not creatable in
>   the project are grayed out with a reason.

### Matching the Disc's Frame Rate to a Video

On an HD Blu-ray, right-click a video asset in the **Project** panel and choose **Same as Source Frame Rate**: the
disc's Blu-ray video takes the format at its current size whose frame rate is the video's, and the status bar says
**Blu-ray video set to ‹format›**. One **Edit ▸ Undo** takes it back.

> **Details**
>
> - Only the frame rate changes; the size (1920×1080, 1440×1080 or 1280×720) stays as chosen in the **Disc** panel.
> - At 1080 lines a 29.97 or 25 frames/s video takes 1080i59.94 or 1080i50: the Blu-ray formats at those rates are
>   interlaced, and the video's progressive frames go on the disc as two fields each.
> - A rate no format has at that size (50 or 59.94 at 1080 lines, 30) is refused: choose a format in the Disc panel.
> - The rate the video declares is used. A video whose pictures are not evenly timed (MPEG-2 with soft pulldown) is
>   refused; a variable-frame-rate file is taken at the rate it declares, so use a fixed-rate video as the reference.
> - The clips themselves are imported and transcoded as before.

### Quality Presets

Quality presets define video bitrate, rate control method, and audio settings together. The default is **Automatic**
(the build sets rates to fit titles on the disc). Videos with a selected preset use that rate; other videos share the
remainder.

| Rate Control | Description |
|---|---|
| VBR, 1 Pass | Average bitrate equals the target, fluctuating up to the maximum. **Automatic** uses it too. For MPEG-2 it first looks quickly over the whole clip, writing nothing (the first 20 % of the progress bar), so it keeps bits for hard scenes still to come: about 1.5 times as long as without that look (HD video made into a DVD about twice as long, nearly as long as 2 Pass). What it saw is kept in the transcode cache, so a conversion at only another bitrate (when an added title changes the **Automatic** rate, for example) does not look again (about 30 % faster for a DVD, about 25 % for an MPEG-2 Blu-ray). H.264 made by the processor gets such a look too (about 15 % longer). |
| VBR, 2 Pass | First analyzes the entire video, then converts allocating more bits to complex scenes. Takes twice as long. |
| CBR, 1 Pass | Constant bitrate (maximum equals target). |

DVD audio is **Dolby Digital** (stereo at 192 kbit/s, 5.1 at 448 kbit/s) or **PCM** (48 kHz / 16-bit; stereo uses
1.536 Mbit/s and 5.1 uses 4.608 Mbit/s, reducing the rate available for video in that title).

> **Details**
>
> - DVD presets (from Encore): For NTSC: **NTSC DV 23.976 High quality 4Mb VBR 2 Pass**, **7Mb VBR 2 Pass**, **8Mb CBR 1
>   Pass**, **NTSC DV 23.976 Low quality 4Mb CBR 1 Pass**, **NTSC DV High quality 4Mb VBR 2 Pass**, **7Mb VBR 2 Pass**,
>   **8Mb CBR 1 Pass**, **NTSC DV Low quality 4Mb CBR 1 Pass**, **NTSC Progressive High quality 7Mb VBR 2 Pass**. For
>   PAL: the same items excluding 23.976 variants. Your own presets come before them, apart, as in Encore, and
>   **Automatic** after them.
> - 23.976 presets apply film treatment: Video becomes progressive at 23.976 fps, displayed with 3:2 pull-down (the disc
>   plays at 29.97, reducing picture count to 4/5ths and increasing bits per picture).
> - **Automatic** and the other presets (the 29.97 ones) do the same with a progressive video of 23.976 or 24 pictures a
>   second, such as a movie, as in Encore (its GOPs 14 pictures at most). It moves as smoothly as a movie DVD from a
>   shop, and a player and a TV that can show 24 frames show the movie's own. With **Use Frame Blending**, the video is
>   made 29.97 frames a second with the 3:2 pull-down in the frames (each picture in three fields and two in turn), which
>   takes more bits and cannot be shown as 24 frames. So is a file whose frame rate changes on the way.
> - High / Low quality refers to the encoder's motion search effort (Encore quality levels 5 and 2). Low is faster; at
>   the same bitrate, pictures are slightly coarser.
> - Converted MPEG-2 video (DVD and 1080i HD Blu-ray) is encoded with I B B P … GOPs, of up to 18 pictures on a DVD (15
>   for PAL, 12 for film) and a little under a second on an HD Blu-ray. A new GOP (an I picture) starts where the scene
>   changes (the new scene's pictures are not made from the scene before).
> - Standard-definition video that is converted (DVDs and SD Blu-rays, in MPEG-2 and in H.264) is made in the colors
>   of standard-definition video, as Encore makes it (BT.601: SMPTE 170M for NTSC, BT.601's 625-line colors for PAL),
>   and the video says so. HD video is BT.709.
> - An SD Blu-ray's H.264 says the pixel shape the Blu-ray format allows, as Encore's: 10:11 (4:3) or 40:33 (16:9) on
>   NTSC, 12:11 or 16:11 on PAL.
> - Blu-ray presets (from Encore for the project format): **High Quality** (25 Mbit/s, max 30), **Long Form** (9 Mbit/s;
>   progressive formats use 8, max 11), **Maximum Quality** (35 Mbit/s; max is 35 for H.264 and 40 for MPEG-2). Followed
>   by **Automatic: ‹format›**. Your own presets come first here too, apart. MPEG-2 Long Form uses slightly less motion
>   search effort (quality 3).
> - Videos going directly onto the disc show **Don't Transcode**. You can still select a preset for them; doing so
>   triggers re-conversion. Changing presets requires recreating completed conversions.
> - **File ▸ Transcode ▸ Edit Quality Presets…** allows saving up to 32 custom presets (usable in any project). As in
>   Encore, one preset is shown at a time: pick it in **Preset:**, beside which the new-preset icon (**New Preset**) and
>   the trash icon (**Delete**) add and delete one. A preset has its **Name:**, **Disc:** (**DVD** or **Blu-ray**),
>   **Encoding:**, **Bitrate:** (the video's), quality (1–5), and for Blu-ray, also the **Peak** rate. A DVD preset also
>   has its **Frame Rate:** **29.97 / 25** (the TV standard's own) or **23.976**: film, as Encore's "NTSC DV 23.976 …"
>   presets, offered in an NTSC project only.
> - A Blu-ray preset has its **Codec:**, as Encore's Blu-ray presets are of one: **MPEG-2** or **H.264** (offered for that
>   codec's formats only), or **MPEG-2 or H.264** (every format; the presets of the versions before 0.1.0-alpha.31). An
>   H.264 preset has no GOP and no **Minimum Bitrate:**, as Encore's.
> - A preset has its **Field Order:**, as Encore's: **Automatic (based on source)** (an interlaced video's own order,
>   else DiscCraft's: a DVD's fields made of a faster video's pictures bottom first, an NTSC SD Blu-ray's bottom first,
>   the others top first), **Upper**, **Lower** and, for a DVD at 29.97 / 25, **None (Progressive)**; a DVD preset at
>   23.976 has **None (Progressive)** and **Automatic (based on source)** only, which make the same film. **Upper** and
>   **Lower** make the fields of the disc's frames come in that order. An interlaced video at the disc's rate whose fields
>   come the other way round has them swapped, as Encore swaps them: each line of a field is made of the two lines of the
>   other field around it, half a line apart, so the picture is a little softer. Fields made of the pictures of a faster
>   video (59.94p, 50p) or of interlaced video of another rate come in the order chosen, each picture whole. A
>   progressive video at the disc's rate stays whole frames, only marked in that order. **None (Progressive)** makes
>   each frame one moment: an interlaced video's that of its field at the frame's time, made a whole picture by
>   DiscCraft's deinterlacing; a faster video's picture at the frame's time. A Blu-ray's progressive formats have no
>   fields either way. Changing it makes the conversion again. The built-in presets and your presets that leave it at
>   **Automatic (based on source)** make the fields as before.
> - A preset also has its GOP, as Encore's: **M Frames:** **2** (one B picture between the reference pictures),
>   **3** (two, DiscCraft's own) and on to **8** (seven) for a DVD preset, in a list; **2** or **3** for a Blu-ray
>   preset, as two buttons. DiscCraft puts at most M − 1 B pictures between the reference pictures, fewer where more
>   would cost more bits. **N Frames:** is the frames of a GOP, the multiples of M from 8: up to 18 for a DVD
>   (**Automatic**: the longest the DVD takes, 12 for film), up to 60 for a Blu-ray (**Automatic**: a second, MPEG-2 a
>   little less). With an M of 4 to 8 it is as Encore's, without **Automatic**: a list where M has three or more of
>   them, two buttons where it has two (M 5, 6 and 8) and the number alone where it has one (M 7: 14). Choosing another
>   M keeps N where the new list has it, else makes it 15, else 12, else the nearest to 15, as Encore's (an **Automatic**
>   N too, for an M of 4 to 8). A DVD takes 18 frames at the most (15 for PAL, 14 for film), a Blu-ray a second of them
>   (two for H.264 whose peak is 15 Mbps or less): a longer one is made that long, and **Check Project** says so.
>   Chapters and new scenes still start a GOP sooner. An M above 3 seldom looks better: at the same bit rate, five
>   filmed clips (PAL, 3 and 6 Mbps) lost more the larger M was, 0.2 to 2.4 VMAF points on average (up to 4.9 with
>   fast motion, M 8 the most), while slow ones stayed about the same or gained a little. And its sound: a DVD
>   preset's **Audio:** (Dolby Digital or PCM) and, for Dolby Digital, its **Audio Bitrate:** 64 to 448 kbps; a Blu-ray
>   preset's **Audio Bitrate:** of its Dolby Digital, 64 to 640 kbps (**Automatic**: 192 kbit/s for stereo, 448 for
>   5.1; 5.1 takes 160 at the least). The disc's estimate counts that rate. Changing them makes the conversion again.
> - **Minimum Bitrate:** (VBR only; **Auto**: none) is the least rate the video keeps to. Where it would take less (a
>   still picture, with next to nothing to code), the pictures are filled up to it with zero bytes, which MPEG-2 allows
>   before any start code, and the rest of the video gives up as many bits, so the average stays the preset's
>   **Bitrate:**. The pictures are quantised as without it: a still does not look better for it. On a Blu-ray it is
>   MPEG-2's only (the H.264 encoder keeps a target and a peak).

### Pixel Shape

Right-click in the Project panel and choose **Interpret Footage…** to set the pixel shape for a video. Use this when a
file incorrectly reports (or omits) pixel aspect ratio, causing pictures to look stretched or squashed vertically or
horizontally.

> **Details**
>
> - **Use the asset's pixel aspect ratio** (default) follows the file's report (a 4:3 or 16:9 SD AVI, Motion JPEG,
>   uncompressed or DV, gives it in its OpenDML header). The name beside it is the one Encore gives: square pixels,
>   or standard definition's at 4:3 or 16:9 named for the project's standard (**SD NTSC (0.9091)**,
>   **SD NTSC Widescreen (1.2121)**, or PAL's). A picture the size of a DVD frame (704 or 720 by 480 or 576) that
>   states square pixels or no shape is named **SD NTSC (0.9091)** in an NTSC project though it is drawn of square
>   pixels, and MPEG-1 and MPEG-2 video are named **Square Pixels (1.0)** whatever its shape, as in Encore. **Specify pixel aspect ratio** offers: Square
>   Pixels (1.0), D1/DV NTSC (0.9091), D1/DV NTSC Widescreen 16:9 (1.2121), D1/DV PAL (1.0940), D1/DV PAL Widescreen
>   16:9 (1.4587), Anamorphic 2:1 (2.0), HD Anamorphic 1080 (1.333), DVCPRO HD (1.5).
> - Thumbnails, monitor, and conversions all follow the selected shape; completed conversions are recreated. New
>   timelines created from this video become 16:9 or 4:3 based on the selected shape.
> - Videos going directly onto the disc (MPEG-2 for DVD) are not transcoded for the shape you choose but enter declaring
>   it (using a copy in the build cache with only header bits changed). One of another shape than its timeline (a 4:3
>   video on a 16:9 timeline, for example) is transcoded like any other video, with black bars to keep its shape. So is
>   one that changes its shape, size, or frame rate within the part that plays (a broadcast recording that goes from 4:3
>   to 16:9, for example): each picture keeps its own shape. Trimmed to the part before the change, it goes onto the disc
>   directly. In a transport or program stream (`.ts`, `.m2ts`, `.mpg`, `.vob`), every picture's header is seen while the
>   file is read on import, so a part of a few pictures (an advertisement in another shape) is found too. A recording
>   imported with 0.1.0-alpha.31 or an earlier version is read through once more for it, and for where its Dolby Digital
>   changes its form in the same reading, the first time the check, the estimate or a build asks about either (as long as
>   reading the file takes; those versions did not find such a part). In MP4, MOV and Matroska, every key picture is looked
>   at after import, while you go on working (a few seconds for a recording of hours), so a short part is found too. What
>   is found of a file that changes while it is read (a recording still being written) is found again once it stays as it
>   is.
> - MPEG-2 for DVD with longer GOPs than DVD-Video allows (more than 18 frames in NTSC, 15 in PAL, counted as they are
>   shown) is transcoded too; many editing programs and converters write GOPs of half a second to a second. Where only a
>   few are too long, up to a quarter of what plays, just those are transcoded and the rest goes onto the disc as it is
>   (video 720 pixels wide). Of such a long GOP, the first pictures, as many as a DVD's GOP holds (from its I picture to a
>   P picture in it, and only up to a chapter inside them), go on as they are in the file too, and only the rest is
>   transcoded (of long GOPs one after another, the first one's). Trims and chapters snap to its GOPs, but inside the
>   long ones they stay on any frame. Only the part that plays counts: with the long ones trimmed off, the file goes onto
>   the disc directly (such a trim snaps to a GOP).
>   To keep all of a file as it is, make it with shorter GOPs: 15 frames or fewer fit both. The reason
>   appears when hovering over the asset's **DVD Transcode Status** in the Properties panel, with the length and place of
>   the longest GOP, and in the project check.
> - H.264 that goes onto a Blu-ray directly is not transcoded for its GOPs, but the project check tells of one longer than
>   a Blu-ray's: a second, or two in video that is never faster than 15 Mbit/s. x264 writes GOPs of up to 250 frames
>   unless it is told otherwise (`--keyint 24` for 23.976 frames a second), and so do many programs that use it. Chapters
>   and jumps go to the start of a GOP, so ten seconds may pass between the places a player can go to. Select a preset to
>   transcode the file.
> - MPEG-2 for a Blu-ray (HD or SD) with a GOP longer than a second anywhere in the file (more than 24 frames at 23.976
>   frames a second, 30 at 29.97, 25 at 25, 60 at 59.94; at 1080i 25, more than 30 frames, as Encore keeps it) is
>   transcoded whatever its bitrate, as in Encore, even with the long GOP trimmed off. The reason appears when hovering over the asset's **Blu-ray Transcode Status** in the Properties
>   panel, with the length and place of the longest GOP. With **Keep source video** on, it goes onto the disc as it is, and
>   the project check tells of the GOP.
> - Video for a Blu-ray (HD or SD) whose headers ask a player for a larger buffer than its level allows is transcoded, as
>   in Encore: MPEG-2 by its sequence header (more than 7.34 Mbit at High-1440 level, the level of 1440 x 1080 and of
>   1280 x 720 from many encoders; 9.78 Mbit at High level; 1.84 Mbit, a DVD's, at Main level), H.264 by its HRD
>   parameters (more than its level's: 93.75 Mbit at level 4.1 in High profile; but see the next point). A player has only the level's buffer,
>   and need not play such video. The reason appears when hovering over the asset's **Blu-ray Transcode Status** in the
>   Properties panel, with both buffers. With **Keep source video** on, it goes onto the disc as it is, and the project
>   check tells of it.
> - H.264 within its level whose HRD parameters ask for more than a Blu-ray player has (a buffer of 30 Mbit, filled at
>   40 Mbps: what DiscCraft's own H.264 says), or for more than its level allows, is looked at as a whole: when its
>   pictures need no more than a player has, which is what most such video needs, it goes onto the disc as it is, and
>   only its headers are written anew, as DiscCraft writes them for what it converts (the HRD parameters, and the
>   messages that say when each picture is decoded; not a bit of a picture changes, and each is shown as before). Exports
>   of graphics cards' encoders often ask for too much: NVIDIA's encoder asks for a buffer of two seconds at the bitrate
>   set for it (40 Mbit at 20 Mbps), while an export of a camcorder's clip at 20 to 25 Mbps needs 5 to 12 Mbit. Encore
>   converts all such video. Only H.264 that does need more is converted, and H.264 below level 4.0, or whose pictures
>   keep more frames in a decoder than the stream says or its level allows (as ffmpeg sets it by default, NVIDIA's encoder
>   refers to B pictures and to four frames, and its 1080-line exports keep a fifth one while a B picture waits to be
>   shown: a player that has room for four may show them out of order); the reason says the buffer is more than a
>   Blu-ray player has. The whole file is read for it once, while the project's estimate and status
>   are worked out (they show what they had until then), and remembered while the file stays as it is. Camcorders'
>   AVCHD, x264's Blu-ray settings (40 Mbps and 30 Mbit exactly) and video that says nothing of its buffer go onto the
>   disc as they are, unchanged (but for one bit: such video that says nothing of its buffer, says a fixed frame rate
>   and has a picture missing here and there says no fixed rate on the disc, as its pictures are not all a frame apart;
>   not a bit of a picture changes). With **Keep source video** on, H.264 that needs no more gets its headers written
>   anew too, and the rest goes onto the disc as it is, and the project check tells of it: some players may not play it
>   right.
> - Any other H.264 that goes onto a Blu-ray directly is transcoded when a decoder would keep more of its frames than the
>   stream says or its level allows, at the times its pictures are decoded and shown on the disc (see
>   [H.264 from a Graphics Card's Encoder](#h264-from-a-graphics-cards-encoder)), or when its messages (picture timing
>   SEI) say times its pictures cannot be decoded at and its headers cannot be written anew (below level 4.0, or a
>   player's buffer does not hold its pictures). The reason appears when hovering over its **Blu-ray Transcode Status**.
>   Most video is told from its headers and times alone, without reading it: x264's (which says what a decoder keeps, at
>   the times it says itself), and video whose frames referred to and pictures waiting to be shown are no more than that
>   many. Other video is read through once, with the estimate and status as above, and the reading stops at the first
>   picture too many (NVIDIA's exports that refer to B-pictures within their first second; one without, or without
>   B-pictures, to its end). With **Keep source video** on, it goes onto the disc as it is, and the project check tells
>   of it.
> - In a title where H.264 that goes onto a Blu-ray directly and says what buffer it needs (x264 set for a Blu-ray,
>   NVIDIA's encoder, a camcorder) plays beside what DiscCraft converts (another clip, black in a gap, the frames before a
>   late first picture, pictures converted between two recordings) or beside video whose headers DiscCraft writes anew,
>   the video that goes on directly gets DiscCraft's headers too (the HRD parameters and the messages), at level 3.2, 4.0
>   and 4.1 (saying 4.1, which allows all that 3.2 and 4.0 do) when a player's buffer holds its pictures: a player's buffer
>   then goes on from part to part through the title, as it has to on a Blu-ray, and every part says that a decoder keeps
>   as many frames (where that changed, a decoder could drop the pictures it had not shown yet). So does a title of such
>   video alone whose recordings do not say alike whether they say a buffer, which buffer they say (its rate and size:
>   8 Mbit/s and then 40, say), or how many frames a decoder keeps, and so does one recording in a transport stream, an MKV
>   or an MP4 whose parameter set says another buffer on the way (a camcorder's recordings or a broadcast's programmes in one
>   file, at level 4.0 and 4.1: each of its parameter sets says DiscCraft's). Not a bit of a picture
>   changes. For it, such video is
>   read through once more the first time the disc is built; that its headers can be written is remembered in the media
>   cache while the file stays as it is. A 1080-line title whose clips that go
>   on directly are mostly 1440 x 1080 (a camcorder's AVCHD, a broadcast recording: counted by clips, as for HDV's
>   MPEG-2 below) has what it converts made 1440 x 1080 too, shown 16:9, so that the frame stays one size from part to
>   part; its 1920 x 1080 clips that go on directly stay so. Where its headers cannot be written (below level 3.2, a
>   player's buffer does not hold its pictures, or clips of 1440 x 1080 and 1920 x 1080 that go on directly are in one
>   title), the parts keep their own as before, and `check-disc --streams`
>   ([20](20-command-line.md#20-command-line-and-scripts)) says that the buffer is not said all through, or does not go
>   on from one part to the next.
> - For still images, **Ignore alpha channel** is also available (draws colors as-is without using transparency; useful
>   for broken alpha channels). If nothing is selected, a still image's pixels have the shape its file states (a PNG's
>   pixel dimensions, a Photoshop document's pixel aspect ratio); a file that states none uses Square Pixels, also at
>   DVD frame sizes (720×480, 720×576), as Encore does.

### Metadata

**Window ▸ Metadata** lets you view and edit XMP metadata for the selected asset's file (or its video if it is a
timeline). Leaving an input field or pressing Enter writes that item immediately (clearing it deletes the item).

> **Details**
>
> - At the top are a search field (filters items containing text in name or value), the selected file's name, and
>   **Reload**. Below are 12 categories (Dublin Core, Basic, Rights Management, Media Management, Basic Job Ticket,
>   Paged-Text, Dynamic Media, Adobe PDF, Photoshop, and three EXIF groups). Expanding a category lists all standard
>   items for it, even if empty.
> - Items editable in Encore have input fields (lists like Creator or Subject are separated by ;. Rating is a dropdown;
>   Marked is a checkbox). Others show values only; structural items open with ▸.
> - Write destination: If a sidecar exists (`Name.xmp` or `Name.ext.xmp` next to the media), it writes there. PNG, JPEG,
>   and MP4 write inside the file (MP4 appends at the end, so video data is not moved). Others (MOV, MPEG, PSD, etc.)
>   create a new sidecar.
> - Commands are `asset.getMetadata` and `asset.setMetadata` (items use forms like `dc:title`).

### Markers, Copy, and Duplicate

- **Edit ▸ Update Markers from Source (Replace All Markers)** (Ctrl+F): Replaces chapter points in the Viewer's timeline
  with chapters embedded in that video file (MKV, MP4).
- Right-click in the Project panel or use the **Edit** menu to **Copy** / **Paste** (Ctrl+C / Ctrl+V) or **Duplicate**
  (Ctrl+D) menus (per page), timelines, slideshows, playlists, and chapter playlists. As in Encore, a duplicate is named
  **‹name› copy** (**‹name› copy 2** and so on when that name is taken) and is placed in the same folder. Links to other
  items remain unchanged; links to itself point to the duplicate.
- **Paste** makes the copy in the Project panel and the Menus panel. With the Menu Viewer in use (click its empty area
  first), it puts the row copied last on the menu there instead, as in Encore and as dragging it onto the menu does: a
  timeline, menu (the menu itself too), slideshow, playlist or chapter playlist makes a button that plays it, where the
  Library's **Place** puts one ([9.1](09-menus.md#91-how-to-create-them)), and no copy of it. **Copy** keeps an asset
  too: there a video makes a new timeline of it and a button that plays it, a sound becomes the menu's audio, and a
  picture is placed in the middle at its own size. In the Project panel **Paste** is grey for an asset, and with the
  Timeline Viewer in use it is grey for a copied item. **Duplicate** makes a copy wherever the Edit menu has it: as in
  Encore, with the Flowchart, the Monitor or the Properties panel in use the Edit menu has only **Undo**, **Redo**,
  **History** and **Preferences…** ([26](26-screen-reference.md#26-screen-reference)), and buttons chosen in the Menus
  panel can be copied but not cut or duplicated.
- New items are named as in Encore: an empty timeline **Untitled Timeline**, a timeline of a file the file's name, a
  slideshow **Untitled Slideshow**, a chapter playlist **‹timeline› Chapter Playlist**, a playlist **Untitled Playlist**,
  a folder **Untitled Folder**, a menu the name of the Library's default menu it is made from (**Plain Dark**; an empty one
  of a set with no menu is **Menu**). When another item has that
  name, the lowest number that is free goes after it (**Untitled Timeline 2**; the number of an item deleted is given
  again). Timelines, slideshows and chapter playlists count each other's names; playlists, menus and folders only their
  own kind's (a folder those in the same folder). Capital and small letters are different letters. A name you type, or
  give an item later, is kept even when another item has it, and items made before keep their names.
- A menu's number is not given again while the project is open, as in Encore: after a menu is deleted, or its making
  undone, the next menu takes the next number (**Plain Dark 2**, then **Plain Dark 3** with no menu left). A menu given another name
  keeps its first name's number, and its new name is not counted (the next menu may have the same name). Once the
  project is opened again, the names of the menus it has are what count.
