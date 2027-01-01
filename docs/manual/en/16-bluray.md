# 16. Making a Blu-ray Disc

[Contents](README.md) · Previous: [15. Making a Disc Label](15-labels.md#15-making-a-disc-label) · Next: [17. Advanced Techniques](17-advanced.md#17-advanced-techniques)

> **In this chapter**
>
> - Create a Blu-ray disc
> - Use features specific to Blu-ray (HD video, pop-up menus, etc.)
> - Make a pop-up menu shown over the playing video ([16.1](#161-pop-up-menus))

You can build the same project as a Blu-ray. Switch the authoring mode in **File ▸ Project Settings…** or the **Disc**
panel, and choose the video size SD (MPEG-2) / HD (H.264) in the **Disc** panel. A DVD made a Blu-ray takes the format
of a new Blu-ray, as in Encore: **1920x1080 59.94i** (NTSC) or **1920x1080 50i** (PAL) with the Blu-ray codec **H.264
(every format)** (Project Settings shows it before **OK**, and **Edit ▸ Undo** gives the DVD back). A project that was a
Blu-ray before gets its own format and codec back, also an SD Blu-ray with the codec **Automatic (MPEG-2 for SD and
1080i)**, as in Encore. One made a DVD in 0.1.0-alpha.30 or earlier cannot be told from a DVD that never was a Blu-ray,
so it comes back in 1080i: choose **SD (MPEG-2)** again.

![Blu-ray project](../images/en/bluray/bluray-window.png)

![Blu-ray build panel](../images/en/bluray/bluray-build.png)

- Blu-ray video is either SD (720×480 / 720×576) or HD. For HD, 1080p (23.976 / 24) and 720p use H.264, while 1080i
  (59.94 / 50) uses MPEG-2. A new project starts in 1080i with H.264, as in Encore (its Blu-ray codec is **H.264 (every
  format)**. See [2.2](02-getting-started.md#22-new-project)).

  > **Details**
  >
  > - If you set the disc's **Blu-ray codec** to **H.264 (every format)**, 1080i also uses H.264 (as interlaced frames.
  >   The bitrate follows H.264 standards).
  > - For SD, you can use MPEG-2 like DVD, or if you choose **H.264 (every format)**, it uses 720×480 / 720×576 H.264
  >   (as interlaced frames. Pixel shape matches the title's 4:3 / 16:9 aspect ratio. The bitrate is determined
  >   similarly to HD H.264. Menus remain MPEG-2). Either way the colors are those of standard-definition video (BT.601),
  >   as in Encore.
  > - Each title is made in the format nearest its video, as in Encore, which can be another than the project's: see
  >   [The format of each title](#the-format-of-each-title).
  > - If you choose **MPEG-2 (every format)**, 1080p and 720p also use MPEG-2 (as progressive frames at that format's
  >   frame rate. The bitrate follows MPEG-2 standards).
  > - You can also select the codec for each video (**Transcode Settings…**. See [5.1](05-assets.md#51-how-to-import)).
  > - Some 1080 formats have a width of 1440 (1440x1080 at 59.94i / 50i / 23.976p / 24p). These are HDV or AVCHD sizes,
  >   where pixels are horizontally elongated for 4:3, making them appear as 16:9.
  > - Video is created at a width of 1440, while menus and subtitles remain at 1920×1080 as per Blu-ray specifications.
  > - Media shot at 29.97 fps or 25 fps becomes HD at the same speed if you choose 1080i 59.94 / 50 (Blu-ray specs do
  >   not include 1920×1080 at 29.97p / 25p, so each frame is split into two fields for 1080i).
  > - The bitrate for HD video is an average of 12 Mbps for H.264 and 25 Mbps for 1080i MPEG-2.
  > - If titles are too long to fit on the disc, the bitrate is automatically lowered until it fits (down to 3 Mbps for
  >   H.264 and 8 Mbps for MPEG-2. If it still does not fit, the build fails).
  > - The capacity meter and the project check also estimate based on this bitrate. What putting the streams in the
  >   Blu-ray's packets adds (the packets' headers, the tables and the clock, what the last packet of each picture and sound
  >   frame leaves empty) and what the hardware encoder ([18.7](18-preferences.md#187-memory)) makes of its video beyond
  >   the target are counted as they come out. Only on a full disc where they would not fit is the bitrate lowered further, to
  >   the step at which they do (at a low bitrate, with many sound tracks, or with the hardware encoder).
  > - At a low bitrate, video of very busy pictures (noise that changes every picture, heavy grain) can take more than
  >   its bitrate with the encoder's usual decisions, however low the bitrate. When the processor's H.264 comes out more
  >   than 1 % larger than its bitrate between its first and last seconds, it is encoded again with finer decisions, and
  >   lower while it is still larger, so that it keeps to its bitrate (its conversion takes 2 to 9 times as long).
  >   Other video, also video that takes a little more only at its start or end, is encoded once, as before.
  >   Meanwhile the progress says **Transcoding ‹name› again to keep to its bit rate**: the first pass takes nine tenths
  >   of the bar, and video that is not encoded again goes from there to its end at once. It is encoded again only when
  >   the cache's drive has room for the video once more (the room a build asks for before it begins counts it once);
  >   without that room it is kept as it was first made, larger than its bitrate, and the build goes on and says so at
  >   its end (**The video of ‹names› came out over its bit rate …**, [12.1](12-check.md#121-problems-and-what-to-do)).
  >   Each later build says so too, and the first one after the drive has the room encodes it again. So with video that
  >   0.1.0-alpha.31 or an earlier version made larger than its bitrate so and left in the cache: the first build after
  >   the upgrade encodes it again, or says so where the drive has not the room. Until it is encoded again, its **Blu-ray
  >   Transcode Status** says **Transcoded** while the drive has not the room (the build uses it as it is), and
  >   **Untranscoded** once it has: **Transcode Now** then encodes it again as the build does
  >   ([Pre-converting](05-assets.md#pre-converting)).
  > - `.m2ts` / `.mkv` / `.mp4` / `.mov` files containing H.264 that can be placed directly on Blu-ray, at exactly the
  >   frame rate of its title's format, are recorded without conversion (see [5.1](05-assets.md#51-how-to-import)): 1080p
  >   24 fps on a 23.976 disc makes a 24p title of its own, and 30 or 60 fps, which no Blu-ray format has, is converted.
- Blu-ray supports only HDMV (no BD-J), and menu creation is the same as for DVD.
- **Pop-up Menu** is a Blu-ray menu shown over the video while it plays ([16.1](#161-pop-up-menus)).
- HD (1080p, 720p) uses H.264, and clips are connected by IDR frames, so they appear exactly at the trimmed position
  (this also applies to clips converted for DVD. MPEG-2 files inserted directly cut at GOP boundaries).
- DTS, of files and of videos, can be included on Blu-ray just as on DVD (the core only).
- Subtitles for HD or PAL Blu-rays must have a gap of at least 5 frames from the previous subtitle in the same track.
  The project check flags this (**Subtitle Gaps**), the track heading warns of it, and **Fix Gaps** widens the gaps
  ([11.2](11-subtitles.md#112-editing)).
- The build process is the same (**File ▸ Build ▸ Folder…** / **Image…**). The folder becomes `BDMV` instead of
  `VIDEO_TS`. Project Preview and Monitor play back the built Blu-ray, including pop-up menus.

### The format of each title

While no format is chosen for a video in **Transcode Settings…** (**Use Project Settings**; [5.1](05-assets.md#51-how-to-import)),
the titles that start with it are made in the first of these that is a Blu-ray format, as in Encore:

1. The video's size at the video's frame rate
2. The video's size at the project's frame rate
3. The project's size at the video's frame rate
4. The project's format

The Blu-ray formats are 1920×1080 and 1440×1080 at 23.976 and 24 frames a second and as 1080i 59.94 and 50, 1280×720 at
23.976, 24, 50 and 59.94, 720×480 at 59.94i and 720×576 at 50i, on NTSC and PAL discs alike. For example:

| Video | On a 1080i 59.94 disc | 1080p 23.976 | 720p 59.94 | 1080i 50 (PAL) | SD (NTSC) |
|---|---|---|---|---|---|
| 1080p at 23.976 or 24 | as it is | as it is | as it is | as it is | as it is |
| 1080p or 1080i at 25 / 29.97 | 1080i 50 / 1080i 59.94 | the same | the same | the same | the same |
| 1080p at 30 | 1080i 59.94 | 1080i 59.94 | 1080i 59.94 | 1080i 50 | 1080i 59.94 |
| 1080p at 50 | 1080i 59.94 | 1080i 59.94 | 720p 50 | 1080i 50 | 1080i 59.94 |
| 1080p at 59.94 or 60 | 1080i 59.94 | 1080i 59.94 | 720p 59.94 | 1080i 50 | 1080i 59.94 |
| 720p at 23.976, 24, 50 or 59.94 | as it is | as it is | as it is | as it is | as it is |
| 720p at 25 | 1080i 50 | 720p 23.976 | 720p 59.94 | 1080i 50 | 480i 59.94 |
| 720p at 29.97 | 1080i 59.94 | 720p 23.976 | 720p 59.94 | 1080i 59.94 | 480i 59.94 |
| 720×480 at 59.94i | 480i 59.94 | 480i 59.94 | 480i 59.94 | 480i 59.94 | 480i 59.94 |
| 720×576 at 50i or 25p | 576i 50 | 576i 50 | 576i 50 | 576i 50 | 576i 50 |
| 1600×900 at 29.97 | 1080i 59.94 | 1080i 59.94 | 720p 59.94 | 1080i 59.94 | 480i 59.94 |

- To make a video in another format, choose it in **Transcode Settings…** (**Dimensions** and **Frame Rate**, on an HD
  Blu-ray). A format chosen there comes first, the project's too.
- SD video goes on an HD Blu-ray in SD, and the player or the television enlarges it. To have DiscCraft enlarge it, choose
  an HD size in **Dimensions**.
- On an NTSC disc, a title at 25 or 50 frames a second (1080i 50, 720p 50, 576i 50) may not play on a player made for
  59.94 Hz countries only. For such a player, choose a format at 59.94 or 23.976 in **Transcode Settings…**.

> **Details**
>
> - DiscCraft differs from Encore where Encore's format would lose motion or detail. 1080p at 30, 50, 59.94 or 60 frames
>   a second is 1080i on a 1080p 23.976 disc, and 1080p30 also on a 720p 59.94 disc (Encore makes them 1080p 23.976 and
>   720p 59.94). 720×480 at 59.94p is 1080i 59.94 on a 1080i 59.94 disc (Encore: 480i 59.94).
> - A timeline with nothing but SD video of one format is SD on an HD Blu-ray. When a still picture or video of another
>   format follows in it, the title is in the project's format, so that HD video stays HD (Encore makes it all SD).
> - The codec is the video's own, else the disc's. On an SD Blu-ray an HD title takes the disc's: H.264 on an
>   **H.264 (every format)** disc, else MPEG-2. HD pictures have square pixels (1440×1080: 4:3 ones).
> - The menus stay in the project's format. A pop-up menu over a title of another frame (720p or SD on a 1080 disc, HD on
>   an SD disc) is the menu on that frame, at the title's rate.
> - The titles of every format share the disc: when they would not fit, the bitrate goes down for all of them.

### HD Blu-ray safeguards

Two check boxes below **Blu-ray codec** in the **Disc** panel. Both are off at first, and they can be turned on only
for an HD Blu-ray.

- **Keep source video**: stops the build when a title's clip cannot go on as it is at its exact source frame rate,
  instead of converting it. Its tip: **Stop if a title clip cannot be copied at its exact source frame rate. A clip's
  own transcode preset still applies.** A transcode setting chosen for the asset is still used. Menus and the video
  that fills gaps between clips are not covered. Project Check names the clips that cannot be copied, each with the reason,
  before the build ([12.1](12-check.md#121-problems-and-what-to-do))
- **Reject audio truncation**: stops the build when sound that starts at or after the end of a title's video would be
  left off (when it is off, that sound does not go on). A title whose sound goes on past its video lasts, as in Encore,
  to the sound's last frame as Encore counts them, black after the video ([Timelines](06-timelines.md)): only sound
  that fills less than three quarters of the frame after that is left off. Its tip: **Stop if the
  build would drop audio units at or beyond the end of the video.** Project Check names the audio tracks that go on
  past the end before the build ([12.1](12-check.md#121-problems-and-what-to-do)). It does not add sound formats,
  prevent re-encoding, or check that all of the source's sound survived editing

A project switched to SD with either on shows **Turn off the active HD-only options to build in SD.**, and
Project Check says so too. Turn it off with its check box before building (in SD neither can be turned on).

For format references and source-to-disc checks, see [Blu-ray format qualification](../../bluray-format-qualification.md).

### Require LPCM for FLAC

A FLAC file used whole on a timeline's audio track goes on a Blu-ray as LPCM, without loss, when the disc's LPCM can
hold it ([5.2](05-assets.md#52-supported-files)). Any other FLAC file is converted to Dolby Digital without a
question. With **Require LPCM for FLAC** on (below the safeguards above, off at first, for SD and HD), the build stops
instead. Its tip: **Stop if a FLAC file on a timeline audio track would be converted to Dolby Digital. Use a
whole compatible file or clear this option to allow conversion.**

- The file has to be 16 or 24 bits at 48, 96 or 192 kHz, in a speaker layout and at a bit rate Blu-ray LPCM has, and
  to be used whole: not cut, not moved from the start of the timeline, not joined to another clip. Project Check says
  which track is not so before the build ([12.1](12-check.md#121-problems-and-what-to-do))
- A file that turns out to be damaged while it is decoded stops the build too, instead of being converted as far as
  it can be read
- It is about what the sound is stored as on the disc. It does not compare the samples, and it leaves the sound inside
  videos, the sound of menus and slideshows, and DVDs alone

## 16.1 Pop-up Menus

A pop-up menu is a menu that a Blu-ray shows over the playing video without stopping it. The remote's pop-up menu
button brings it up and takes it away; use it, for example, to choose another chapter while watching.

1. Make a menu ([9.1](09-menus.md#91-how-to-create-them)). For a menu that chooses chapters, **Menu ▸ Create Chapter
   Index** does it too ([8.3](08-playlists.md#83-chapter-index)).
2. Select the menu, and in the **Pop-up** tab of the Properties panel turn on **Set as Blu-ray Pop-up Menu**. A menu
   with pages is set with all its pages.
3. In the Properties of the timeline it should pop up over, choose the menu as its **Pop-up Menu**
   ([6.5](06-timelines.md#65-end-action-override-remote-menu)). Only menus set as pop-ups are listed. A pop-up menu that
   no timeline or slideshow chooses does not appear on the disc, nor does one without buttons (the project check warns about either). The pop-up appears wherever the
   title is played from (a chapter, after a pop-up button jumps to a chapter, a resumed title): the player loads it
   before the title plays. It appears over the timeline's chapter playlists too. For a slideshow, choose the menu as its
   **Remote Menu** ([7](07-slideshows.md#7-making-slideshows)).
4. **Background Timeline** and **Background Frame** on the menu's **Pop-up** tab choose the video shown behind the menu
   in the Menu Viewer. The list holds the timelines that chose this menu in step 3. They are for seeing how the menu
   looks over the video, and do not go onto the disc. A menu with pages gets the same video on every page.

![The Pop-up tab of a menu's Properties](../images/en/bluray/popup-tab.png)

![A pop-up menu shown over its background frame (the Menu Viewer)](../images/en/bluray/popup-viewer.png)

**File ▸ New ▸ Pop-up Menu** makes the Library's default menu as a pop-up menu from the start, and **Create New Pop-up Menu**
in the right-click menu of the Library any menu there ([9.1](09-menus.md#91-how-to-create-them)). To make one from a PSD, **File ▸ Import ▸ Pop-up Menu…** (Shift+Ctrl+K) imports it as a menu that is a pop-up menu
from the start.

Play a title with **File ▸ Preview** and click the **Pop-up Menu** button on the control bar (the grid picture under
the **Title** and **Menu** buttons): the menu appears over the video, and the arrows and Enter choose its buttons
([13.1](13-preview.md#131-project-preview-preview-without-building)). Click it again to take it away. A built Blu-ray
shows it the same way in the Project Preview and the Monitor.

![A pop-up menu brought up over the playing title in the Project Preview](../images/en/bluray/popup-preview.png)

> **Details**
>
> - Elements drawn by the menu (text, images, buttons as designed) appear over the video (the menu background does
>   not).
> - Pop-up menus created from PSD files show only button sets and buttons on pages marked `(#)`. Layers that are not
>   buttons outside these areas (such as a white Background) do not appear.
> - The Menu Viewer also displays only what appears on the disc, over a transparent (checkerboard) background if no
>   background timeline is defined.
> - Pop-up menus with pages (**Menu ▸ Add New Page**) display all pages together, starting from the first page.
> - Buttons to other pages change the page while continuing title playback (up to 254 pages, and up to 254 buttons per
>   page. If exceeded, those buttons behave as usual, leaving the title to go to that page's menu).
> - A pop-up menu stays up while the title goes on (into its next chapter, or within it with the chapter buttons and the
>   chapter number). Where the title's play ends it closes, as on the disc: when its end action plays the same title again
>   as when it goes to another title or a menu (**Next Chapter** on the last chapter and **Run the End Action** too), and
>   at the end of a chapter with an end action.
> - Pop-up menus are Blu-ray only. In a DVD project, they are ordinary menus shown instead of the video.
> - A timeline from a project made with an earlier version whose **Remote Menu** is a pop-up menu also brings that
>   pop-up up (its **Pop-up Menu** takes over when one is chosen).
