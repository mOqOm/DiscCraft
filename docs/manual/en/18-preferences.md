# 18. Preferences

[Contents](README.md) · Previous: [17. Advanced Techniques](17-advanced.md#17-advanced-techniques) · Next: [19. Keyboard Shortcuts](19-shortcuts.md#19-keyboard-shortcuts)

> **In this chapter**
>
> - Learn what you can decide on each page of the Preferences

Choose **Edit ▸ Preferences…** (Ctrl+K). Select a category in the list on the left to see its settings on the right.
Settings take effect when changed, and the window closes with **Close** (Esc, or the × at the top right). Item labels are
aligned in a right-justified column, and descriptions appear in small text below the input fields.

![Preferences (General)](../images/en/preferences/prefs-general.png)

Settings other than menus are saved to this computer's configuration (`config.toml`) and apply to all projects. Menu
settings are saved with the project.

To put the preferences back to their defaults, hold Ctrl+Shift while DiscCraft starts, as in Encore: press them before
you start DiscCraft and keep them down until its window appears (Windows only; a DiscCraft already running is not
reset). DiscCraft asks first: **Ctrl and Shift were held down as DiscCraft started.** **Reset the preferences to their
defaults?** **Don't Reset**, the default (Enter, Esc and closing the question too), starts DiscCraft with the
preferences as they were: holding Ctrl+Shift while clicking a program's icon in the taskbar or Start also runs it as
administrator on Windows, and that resets nothing unasked. With **Reset**, everything on these pages goes back, the
language too, and the status bar says
**Preferences reset to their defaults (Ctrl+Shift held at start)**. The workspaces and their layouts, the recent
projects, the column widths, your quality presets ([Quality Presets](05-assets.md#quality-presets)) and **Window ▸ Tools** stay, and so do the appearance and the themes
the other Craft apps share. The settings file's previous contents stay as its backup
([2.4](02-getting-started.md#24-where-settings-are-stored)).

## 18.1 General

- **Default TV Standard**: The default for new projects (NTSC / PAL).
- **Playback Quality** (High / Draft / Automatic): The image size when playing titles in the Monitor. High uses the
  disc's frame size, Draft uses half that size, and Automatic (default) halves only HD larger than 1280 × 720 (so
  1080-line titles play smoothly).
- **Reset Warning Dialogs…**: Shows again the warnings turned off with **Don't show again** (the DVD build's **Non-DVD
  Feature Warning**, [14.1](14-build.md#141-build-panel); **Too Many Buttons** for a menu imported into a DVD project,
  [9.2](09-menus.md#92-buttons); **Edit Still Duration** for a picture put on a timeline,
  [6.1](06-timelines.md#61-creation)). As in Encore, it first opens **Reset Warning Dialogs**, which lists the warnings
  turned off, each ticked: **OK** shows again those left ticked, **Cancel** none. Grey while none is turned off.
- **Autosave** (Off / every 5, 10, 15, 30 or 60 minutes; every 10 minutes at first): Keeps a copy of a project with
  unsaved changes at this interval. If DiscCraft ends unexpectedly, the next start shows **Recover Unsaved Work** before the welcome screen:
  **Recover** opens what was in it (unsaved, saving to the original file), **Discard** deletes the copy, and closing the
  dialog asks again at the next start. A copy that cannot be opened (cut short, or saved by a newer DiscCraft) is moved,
  whole, into `Unopened` in the folder of the copies and is not offered again; the status bar says where it is
  ([23.5](23-troubleshooting.md#235-messages)), and the copy left before it, if any, is offered next. A save of the
  recovered project asks first when another program saved the original file after the run that ended last opened or
  saved it ([2.3](02-getting-started.md#23-saving)). The copy of a DiscCraft that still runs is not offered, also when the
  folder of the copies was deleted while it ran: its next autosave writes the copy there again, as that DiscCraft's.
  A copy that another DiscCraft has recovered is left to it: a DiscCraft started with it, which asked about the same copy,
  neither opens nor deletes it, and the status bar says that it is open there ([23.5](23-troubleshooting.md#235-messages));
  one started after it does not ask about it.
- **Play a sound when a build or a disc is done** (on at first): The system's sound when a build or a disc writing has ended
  or failed ([14.5](14-build.md#145-build-progress)). On Linux it needs `canberra-gtk-play`.
- **Check for Updates at Startup** (default off): Asks GitHub for a newer release each time DiscCraft starts. When off,
  DiscCraft asks only when you choose **Help ▸ Check for Updates…** ([23. Troubleshooting](23-troubleshooting.md#23-troubleshooting)).

## 18.2 Audio/Video Output

As in Encore, the page has two groups.

- **Audio Out**: **Audio Output Device…** opens **Audio Hardware Settings**, where you choose how playback in the
  Monitor and Preview sounds. Its one tab, **Output** (DiscCraft records nothing, so it has no input tab), has:
  - **Enable Devices**: The device that plays the sound: **System default** or one of the output devices (one at a time).
    A device that is no longer there falls back to the system's default; when it goes during playback, the sound comes
    back on it after a moment, from the middle.
  - **Buffer Size**: **Samples:** sets how much sound the device holds ahead; **Default** gives it back to the device's
    own size (**The device's own**, at first). A larger buffer plays more smoothly on a busy computer and starts the
    playback later: the first picture stays up while it waits for the sound, which is heard from its start, so that the
    two stay together. On a timeline of short clips, the Monitor also makes more of the clips ahead ready, as the output
    takes their sound sooner, and takes more memory. A device that does not take the size chosen plays with its own.

  **OK** keeps the choice, **Cancel** leaves things as they were. Both take effect when playback starts next.
- **Video Out**:
  - **Audio Device:** The same device as **Enable Devices** in **Audio Hardware Settings** (System default or one of the
    output devices); choosing it here changes it there too.
  - **Video Device:** Displays the video from the title playing in the Monitor or Preview on another display in full
    screen, or in **A window of its own** (Off / A window of its own / Connected displays). Pressing Esc in that window
    turns it off.
  - **Disable video output when in the background.** (On by default): Hides the output windows while no DiscCraft
    window is in the foreground.

> **Details**
>
> - When displaying full screen on another display, DiscCraft windows remain above other windows and the taskbar of that
>   display while you work (except if the DiscCraft window is on the same display).
> - Menus are not displayed; only the title video is shown.

![Preferences (Audio/Video Output)](../images/en/preferences/prefs-audio-video.png)

## 18.3 Timeline

- **Still duration**: The length of slides in new Slideshows, and the length a picture put on a timeline starts at in **Edit Still Duration** (default 6 s). **OK** in that dialog keeps the seconds you typed here.
- **Subtitle duration**: The length of subtitles added in the Monitor (default 2 s).
- **Audio Language** / **Subtitle Language**: The language for new tracks (if empty, the disc's audio language, else the interface's).
- **Snap subtitle clips:** (**Disabled** or **Enabled**, a drop-down list as in Encore; **Disabled** by default): When
  enabled, a moved Subtitle Clip snaps to the clips before and after it on its track: its start to the end of the one
  before, its end to the start of the one after (as in Encore). Clips dragged together, and a single video or audio clip,
  snap whatever this is ([6.2](06-timelines.md#62-multiple-video-clips)); with it on, subtitle clips dragged together
  snap to the other subtitle clips too.

## 18.4 Preview

Settings for the player emulated by the Project Preview and Monitor. With the defaults (Widescreen, All regions, No
language, No level), any disc plays as is.

- **TV Mode**: 16:9 Widescreen, 4:3 Letterbox (displays 16:9 titles on a 4:3 screen with top and bottom bands), or 4:3
  Pan & Scan (displays the center of a 16:9 title filling a 4:3 screen, cropping the sides).
- **Player Region Code**: All regions, or one of 1–8. DVDs restricted to other regions will not open in Preview (the
  reason appears in the status bar).
- **Audio Language** / **Subtitle Language**: When the disc does not select a track, chooses the first audio/subtitle in
  this language for the title (this also applies to built Blu-rays opened in Preview).
- **Player Parental Level**: None, or one of 1–8. Discs with a Parental level (Build panel) higher than this will not
  play, just like on a locked player.
- **Preview Playback Quality**: The same selection as **Playback Quality** in General for titles in the Project Preview
  (default is High).

![Preferences (Preview)](../images/en/preferences/prefs-preview.png)

## 18.5 Media

Locations for **Library Content** (items in your Library) and the **Media Cache Database** (remembered lengths,
dimensions, and thumbnails for media files, plus indexes for large files). Each has **Browse…** (place in another
folder), **Default** (reset to next to settings), and **Show in Explorer**. **Clean** empties the media cache.

> **Details**
>
> - Only MKV and transport streams (`.m2ts` / `.ts` / `.mpg` / `.vob`) have indexes. A file is read through to make them
>   the first time it is opened, and large files open immediately on the next launch. After an update to a version that
>   makes its indexes in a new form, such a file is read through once more the first time it is opened.
> - Selecting a folder containing a Library opens that Library; any other folder gets a copy of your
>   items, with their files and your own styles.
> - The cache uses the new folder from the moment it is selected, leaving the previous folder intact.
> - It also remembers how large the video of a menu whose still picture plays under a sound is (DiscCraft encodes a few
>   seconds of each to count it in the disc's size), so that a check or a build after the next launch does not encode
>   them again. A menu or a setting changed, or an update of DiscCraft, has such a menu encoded once more.
> - It also keeps the sound DiscCraft takes out of a transport stream to play and convert it (of a recording whose sound
>   changes, for one), and the Dolby Digital of Dolby TrueHD sound and of WAV files. What has not been used for a month
>   goes when DiscCraft or the command line starts, and is taken out again when it is needed.
> - After **Clean**, files are re-read when needed next (build conversions, in `<Project Name>.cache` beside a saved
>   project or in the build output for a project not saved yet, are not deleted).
> - Nothing is written inside or next to asset files.

![Preferences (Media)](../images/en/preferences/prefs-media.png)

## 18.6 Menus

Defaults for the button routes and the button name synchronization of new menus.

- **Route Buttons Up / Down**: how the up and down arrow keys move. **Wrap Up / Down** wraps at the end of a column
  (**Wrap within Same Column** or **Wrap to Next Column**)
- **Route Buttons Left / Right**: how the left and right arrow keys move. **Wrap Left / Right** wraps at the end of a
  row (**Wrap within Same Row** or **Wrap to Next Row**)
- **Exclude Next and Previous Buttons**: automatic routes leave the Next and Previous buttons out of the rows and
  columns, reached from the buttons at the ends
- **Button Sync Defaults**: whether new buttons start with **Sync Button Text and Name** (changing the button's text
  renames it) and **Set Name from Link** (linking a button names it after the target) on

These are **saved with the project** (routing remains the same regardless of
which computer builds it).

## 18.7 Memory

- **Installed RAM**
- **Transcodes at a time**: Automatic (number of processor cores) or a specific number. Builds and "Transcode Now"
  convert multiple titles simultaneously, using memory for each conversion; reduce the number if you want to leave
  memory for other applications. On Automatic, videos in H.264, HEVC, VP8, VP9 and AV1 are converted for a DVD one at a
  time for every eight threads of the processor, at least two and no more than eight, as more take longer; choose a number,
  and it is that many, up to eight. Of any video, no more are converted at a time than fit in half of the installed memory and in three
  quarters of what is free when the conversion starts. H.264 that the processor makes for a Blu-ray in one pass is
  converted in stretches when the clip is 20 seconds or longer: one at a time for every four threads, up to this number
  and up to eight (about 0.9 GB of memory each for 1080p). With fewer than eight threads, or with 1 here, the clip is
  converted in one piece. The other clips of a title (shorter ones, and those in two passes) are converted several at a
  time, as many as there would be stretches. While DiscCraft converts, Windows gives DiscCraft's window and what plays in it
  the processor first, and the other programs too, unless something plays in DiscCraft.
- **Use the hardware encoder for HD H.264** (Windows. Selectable only when a graphics card encoder is found. Off by
  default): Encodes Blu-ray 1080p and 720p H.264 using hardware instead of the processor. Interlaced H.264 (1080i, and
  an SD Blu-ray's 480i and 576i) is encoded by hardware only on an NVIDIA graphics card that can encode fields (the
  Blackwell generation, such as the RTX 50 series). On an NVIDIA graphics card, progressive H.264 and HEVC video (10-bit too) in an MP4 / MOV / MKV file or a transport
  stream (`.m2ts` / `.ts` / `.mts`)
  (4K or 1440p sources, for example; HDR in HLG or PQ and BT.2020 too, its colors converted as the processor
  converts them), is decoded and encoded inside the card, without pictures coming back to
  the processor, also at another frame rate than the disc's (each frame shows the picture of its time, or that of the film when the file
  has film in more pictures a second, in 8 bits: chapter 5), with black
  bars beside or above and below a picture of another shape, turned upright as its file says (as a phone's often
  is), and as fields on a 1080i disc. An interlaced source goes inside the card too: when the disc is interlaced at
  its height and frame rate (1080i), its fields stay apart, scaled across only; on a disc of another height or rate, or
  a progressive one (720p or 1080p), each field is made a whole picture on the card, exactly as the processor makes
  it. A picture of another size than the disc's is scaled on the card with the processor's filter, that of **Use
  Maximum Render Quality** (even when that is off for the clip). 4K 10-bit HEVC to 1080p goes from 20 frames a second
  to about 300, 1080i (H.264 at 24 Mbit/s) to 720p from about 100 to about 600. Other video (MPEG-2, for example) goes
  the usual way. Video that the processor decodes (such other video, and all video on other makers' graphics cards)
  is encoded by hardware at 90 % of its target bitrate, or at 97 % when it is 36 seconds or longer, or 5 seconds or
  longer on NVIDIA's encoder (at 90 %, a longer one came out 7 to 12 % smaller than its target, and one of 5 to 36
  seconds on NVIDIA's up to 14 % smaller, up to 21 % with a target that is its max, as **Maximum Quality**'s 35
  Mbit/s with a max of 35). A hardware encoder's video can come out larger than its target
  bitrate (in one pass, NVIDIA's came out 2 to 16 % larger in a clip of 12 seconds that cuts to harder pictures, up to
  1 % in a minute). When it is more than 1 % larger, it is encoded once more at a lower bitrate (up to twice more; that
  video takes about twice as long), so the size estimate counts it as at most 1 % larger ([chapter 16](16-bluray.md)).
  On NVIDIA's encoder, a video of 5 to 36 seconds whose target is its max has its max lowered with the bitrate it is
  given, and one encoded once more is given no less than 90 % of its target. The hardware encoders are driven through
  Windows' Media Foundation. On a Windows without it (an N edition without its Media Feature Pack), an NVIDIA graphics
  card's encoder still works through NVIDIA's own interface (NVENC), and the check box can be chosen: the card decodes
  and encodes video in H.264 or HEVC (MP4, MOV and MKV files, transport streams) itself, and makes interlaced H.264
  (1080i, standard definition) of any video when it encodes fields (NVIDIA offers it on Blackwell cards). The processor
  encodes other video, several at a time, as with the check box off. Without such a card no hardware encoder can be
  used there, and the note under the check box says so (nothing else in DiscCraft uses Media Foundation: the video is
  encoded on the processor).
- **Hardware encoding** (**Best Quality** / **Balanced** / **Fastest**. Balanced by default. Selectable only when the
  hardware encoder is used): How the hardware encoder weighs speed against picture quality. Measured on NVIDIA's
  encoder with a Blu-ray's 1080p (15 Mbit/s), Best Quality made 205 frames a second, Balanced 292 and Fastest 318,
  with no measurable difference in the pictures (within 0.02 dB). Other makers' encoders weigh it their own way. It
  does not apply to 1080i (NVIDIA's field encoding).
- **Use the graphics card to scale and convert pictures** (Off by default): Pictures that cannot be passed to the
  encoder as they are (RGB sources, stills, a DVD's pictures) are scaled and converted to 4:2:0 on the graphics card,
  filtered much as Use Maximum Render Quality does (a little different from the default bilinear scaling used when it
  is off). Faster mainly when small pictures are enlarged for a Blu-ray. Without a graphics card that opens, or on
  Windows where the window is drawn with OpenGL ([23.1](23-troubleshooting.md#231-screen-and-assets)), the processor
  does it.

> **Details**
>
> - 1-pass (VBR or CBR) works as is. 2-pass creates a 1-pass first, then adjusts the average and re-encodes only if the
>   size deviates from the target by more than 2% (4–6 times faster than processor 2-pass, with equal or better
>   quality).
> - Video matching the disc's dimensions and color space passes decoded frames directly to the encoder.
> - 1080i H.264 (1440 × 1080 too) is encoded by the NVIDIA encoder, each frame as its two fields (about 2.6 times as
>   fast as the processor, with the same quality). On cards that cannot encode fields, the processor converts it.
> - MPEG-2 (a DVD's video, for example) and videos that the encoder fails on are converted by the processor.
> - On the command line, environment variables choose the same: `DISCCRAFT_HARDWARE_ENCODER=1` (use the hardware
>   encoder), `DISCCRAFT_HARDWARE_SPEED=quality` / `balanced` / `speed` (Best Quality / Balanced / Fastest) and
>   `DISCCRAFT_GPU_CONVERSION=1` (use the graphics card to scale and convert pictures).

## 18.8 Interface

- **Language**: English / 日本語. On macOS it can also be switched in the app menu's **Language**. Until you choose manually, it follows the
  OS display language on each launch (Japanese for Japanese OS, English otherwise).
- **Appearance**: **System** (follows the OS's dark or light), **Dark** (default) or **Light**.
- **Dark Theme** / **Light Theme**: the theme for each appearance: **DiscCraft (Encore)** (default; DiscCraft's colors,
  after Encore's), the built-in themes the other Craft apps have, or a theme in the Craft theme library.
- They switch at once and persist to the next launch. The appearance and the themes are shared with the other Craft
  apps (PhotoCraft and the rest): changing them in one changes them in the others (DiscCraft (Encore) is DiscCraft's
  own; the other apps show their default instead).

![Preferences (Interface)](../images/en/preferences/prefs-interface.png)
