# 25. Command Reference

[Contents](README.md) · Previous: [24. Glossary](24-glossary.md#24-glossary) · Next: [26. Screen Reference](26-screen-reference.md#26-screen-reference)

> **In this chapter**
>
> - Look up every DiscCraft command and its parameters

Everything DiscCraft does is an engine command, and the same can be done from the window, from the command line
(`disccraft-cli exec` / `run`, [chapter 20](20-command-line.md#20-command-line-and-scripts)) and through MCP
([chapter 21](21-mcp.md#21-using-disccraft-from-ai-agents-mcp)). This chapter is the list `disccraft-cli commands`
prints, made from DiscCraft's commands.

> **Details**
>
> - Each line is a command's id, its name (the name the undo history shows) and its parameters (JSON)
> - The `?` of `"name"?:` marks one that can be left out; an `id` is the number of a project item (a command's
>   result or `project.inspect` tells it)
> - A command marked "not undoable" does not go into the undo history (writing files, building, the preview and so on)
> - A `Link` (where a button, an end action, an override and so on go) is `"notSet"`, `"stop"`, `"lastMenu"`, `"resume"`
>   or one of `{"timeline": id, "chapter"?: index}`, `{"menu": id, "button"?: index}`, `{"playlist": id}`,
>   `{"chapterPlaylist": id, "entry"?: index}`, `{"slideshow": id}` (`project.inspect` answers in the same form)
> - A `"timecode"` of a timeline counts frames at the rate its first video clip is converted to, and so do the answers
>   and the window ([6.1](06-timelines.md#61-creation)): 23.976 for film on an NTSC DVD (`00:00:04:12`), an HD Blu-ray
>   title's own format's (1080p23.976: 24 a second), otherwise the TV standard's (NTSC: 29.97, `00;00;04;12`; PAL: 25).
>   Only 29.97 is drop-frame; at 29.97 a timecode with a colon in it counts every frame number, and digits alone
>   (`100000`) are read from the right

## 25.1 Projects (`file`)

- `file.new` — New Project (File); Ctrl+N (Mac: ⌘N); not undoable  
  `{"kind"?: "dvd"|"bluRay", "standard"?: "ntsc"|"pal", "discardChanges"?: bool (in the open window: lose its unsaved changes)}`
- `file.open` — Open Project (File); Ctrl+O (Mac: ⌘O); not undoable  
  `{"path": string, "discardChanges"?: bool (in the open window: lose its unsaved changes)}`
- `file.save` — Save (File); Ctrl+S (Mac: ⌘S); not undoable  
  `{"path"?: string, "moveCache"?: bool (false: the transcodes beside the old project file, or beside the output of a project not saved yet, stay there), "replace"?: bool (true: save over the project's file also when another program saved it after it was opened here)} → {"path", "leftBehind"?: [string] (files of the project that could not be put beside it and are still in the temporary folder)}`
- `file.saveAs` — Save As (File); Ctrl+Shift+S (Mac: ⇧⌘S); not undoable  
  `{"path": string, "moveCache"?: bool (false: the transcodes beside the old project file, or beside the output of a project not saved yet, stay there), "replace"?: bool (true: save over the project's file also when another program saved it after it was opened here)} → {"path", "leftBehind"?: [string] (files of the project that could not be put beside it and are still in the temporary folder)}`

## 25.2 The Project panel and checking (`project`)

- `project.remove` — Delete Item (Project)  
  `{"kind": "asset"|"timeline"|"menu"|"slideshow"|"playlist"|"chapterPlaylist", "id": id}`
- `project.duplicate` — Duplicate Item (Project)  
  `{"kind": "timeline"|"menu"|"slideshow"|"playlist"|"chapterPlaylist", "id": id} → {"kind", "id"} (the copy)`
- `project.rename` — Rename (Project)  
  `{"kind": "asset"|"timeline"|"menu"|"slideshow"|"playlist"|"chapterPlaylist", "id": id, "name": string}`
- `project.setDescription` — Set Description (Project)  
  `{"kind": "asset"|"timeline"|"menu"|"slideshow"|"chapterPlaylist", "id": id, "description": string}`
- `project.createFolder` — Create Folder (Project)  
  `{"name"?: string, "parent"?: folder id}`
- `project.renameFolder` — Rename Folder (Project)  
  `{"folder": id, "name": string}`
- `project.removeFolder` — Delete Folder (Project)  
  `{"folder": id, "withContents"?: bool (true: what is in it goes too, as in Encore; false, the default: it moves up)}`
- `project.moveToFolder` — Move to Folder (Project)  
  `{"id": item or folder id, "folder": folder id | null}`
- `project.check` — Check Project (Project); not undoable  
  `{}`
- `project.inspect` — Inspect Project (Project); not undoable  
  `{}`

## 25.3 Undo and redo (`edit`)

- `edit.undo` — Undo (Edit); Ctrl+Z (Mac: ⌘Z); not undoable  
  `{"steps"?: 1..100}`
- `edit.redo` — Redo (Edit); Ctrl+Shift+Z (Mac: ⇧⌘Z); not undoable  
  `{"steps"?: 1..100}`

## 25.4 Assets (`asset`)

- `asset.import` — Import Asset (Assets)  
  `{"path": string} → {"asset": id, "programs"?: [{"name", "count"}] (a transport stream of several programs: the one with the largest picture is used)}`
- `asset.setPath` — Replace Asset File (Assets)  
  `{"asset": id, "path": "file", "others": bool (also finds the project's other missing files, where they stood beside the old one)} → {"found"?: [asset] (with others), "shorter"?: [{"timeline", "clips", "sounds", "chapters", "empty"}] (video and sound clips that play less of the shorter file, black and silence where it ends; the chapters on that part; the clips with nothing left), "unused"?: [{"timeline", "clips", "sounds"}] (video and sound clips that keep their length in the longer file, or play again only up to the next clip)}`
- `asset.list` — List Assets (Assets); not undoable  
  `{}`
- `asset.getMetadata` — Asset Metadata (Assets); not undoable  
  `{"asset": id}`
- `asset.setMetadata` — Write Asset Metadata (Assets); not undoable  
  `{"asset": id, "fields": {"dc:title"?: string, "dc:creator"?: "name; name", "xmp:Rating"?: "-1".."5", "xmpRights:Marked"?: "True" | "False", …: the properties the Metadata panel edits (prefix:name); an empty string removes one}}`
- `asset.compositions` — EffectCraft Project Compositions (Assets); not undoable  
  `{"asset": id}`
- `asset.setComposition` — Choose Asset Composition (Assets)  
  `{"asset": id, "composition": string | null}`
- `asset.locateTranscoded` — Locate Transcoded File (File ▸ Locate Transcoded File)  
  `{"asset": id, "disc": "dvd" | "bluray", "video": string | null (null: forget), "audio"?: string}`
- `asset.setTranscode` — Transcode Settings (Assets)  
  `{"asset": id, "kbps": number | null (null: automatic), "mode"?: "vbr" | "vbr2Pass" | "cbr" (VBR 1 pass / VBR 2 pass / CBR), "audio"?: "dolbyDigital" | "pcm" (the DVD's sound), "preset"?: string | null (the name of the DVD quality preset chosen), "film"?: bool (23.976 film shown by 3:2 pulldown, for an NTSC DVD; with its own rate only), "quality"?: 1-5 (how hard the encoder looks for movement: 5 for high quality, 2 for low; with its own rate only; left out: unchanged, 5 when automatic), "gopM"?: 2-8 | null (Encore's M Frames: up to M - 1 B pictures between reference pictures; null: 3), "gopN"?: 1-18 | null (Encore's N Frames: the frames of a GOP; made no longer than the DVD takes, 15 PAL, 14 film; null: DiscCraft's), "audioKbps"?: 64 | 80 | 96 | 112 | 128 | 160 | 192 | 224 | 256 | 320 | 384 | 448 | null (the rate of the Dolby Digital made of its sound; 5.1 at least 160; null: by its channels), "minKbps"?: 1000-40000 | null (Encore's Minimum Bitrate: the least rate VBR keeps to, no more than the target; a still that takes less at the finest quantiser stays under it; null: none), "fieldOrder"?: "progressive" | "upper" | "lower" | null (Encore's Field Order: None (Progressive), Upper, Lower; a source in the other order has its fields swapped and moved half a line, a progressive one stays progressive pictures; null: Automatic (based on source)) (the last five with its own rate only; left out: unchanged, null when automatic)}`
- `asset.setBlurayTranscode` — Transcode Settings (Blu-ray) (Assets)  
  `{"asset": id, "kbps": number | null (null: automatic), "maxKbps"?: number (the peak; left out: kbps), "preset"?: string (the name of a quality preset), "video"?: "1080p23.976" | "1080p24" | "1080i59.94" | "1080i50" | "1440p23.976" | "1440p24" | "1440i59.94" | "1440i50" | "720p59.94" | "720p50" | "720p23.976" | "720p24" | null (the format of this video's title on an HD Blu-ray; null: the project settings, codec included; left out: unchanged), "codec"?: "h264" | "mpeg2" | null (the codec of this video's title on an HD Blu-ray; null: the project's; left out: unchanged), "quality"?: 1-5 (MPEG-2 quality; 3 for long-form presets; left out: 5), "mode"?: "vbr" | "vbr2Pass" | "cbr" (how the rate is kept; left out: vbr), "gopM"?: 2 | 3 | null (Encore's M Frames; the CPU's H.264 and MPEG-2 only; null: 3), "gopN"?: 1-60 | null (Encore's N Frames; made no longer than the Blu-ray takes: a second of its frame rate, two of H.264 whose peak is 15000 kbit/s or less; null: DiscCraft's), "audioKbps"?: 64 | 80 | 96 | 112 | 128 | 160 | 192 | 224 | 256 | 320 | 384 | 448 | 512 | 576 | 640 | null (the rate of the Dolby Digital made of its sound; 5.1 at least 160; null: by its channels), "minKbps"?: 1000-40000 | null (Encore's Minimum Bitrate, MPEG-2's only: the least rate VBR keeps to, no more than the target; null: none), "fieldOrder"?: "upper" | "lower" | null (Encore's Field Order of an interlaced format; a source in the other order has its fields swapped and moved half a line; a progressive format stays progressive; null: Automatic (based on source)) (the last five with its own rate only; left out: none)}`
- `asset.fitsBluray` — Fits the Blu-ray Format As It Is (Assets); not undoable  
  `{"asset": id, "video": "sd" | "1080p23.976" | "1080p24" | "1080i59.94" | "1080i50" | "1440p23.976" | "1440p24" | "1440i59.94" | "1440i50" | "720p59.94" | "720p50" | "720p23.976" | "720p24"} → {"fits": bool (whether this video goes into a title of that format without transcoding)}`
- `asset.setRendering` — Rendering Settings (Maximum Render Quality, Frame Blending) (Assets)  
  `{"asset": id, "maxRenderQuality"?: bool (Use Maximum Render Quality: scaling with a Lanczos filter, stretched by the scale when scaling down), "frameBlend"?: bool (Use Frame Blending: a picture that falls between two frames of the source mixes them by nearness)} (what is left out stays as it is)`
- `asset.setIgnoreAlpha` — Interpret Footage (Ignore Alpha Channel) (Assets)  
  `{"asset": id, "ignore": bool}`
- `asset.setPixelAspect` — Interpret Footage (Assets)  
  `{"asset": id, "aspect": [width, height] | null (null: the file's pixel aspect ratio)}`
- `asset.pixelAspect` — Pixel Aspect Ratio (Assets); not undoable  
  `{"asset": id}`
- `asset.pending` — Check Assets Being Read (Assets); not undoable  
  `{}`
- `asset.probe` — Probe Asset Duration (Assets); not undoable  
  `{"asset": id, "wait": bool (default true; false: when not open yet, opens it in the background and returns {"pending": true})}`
- `asset.thumbnail` — Make Asset Thumbnail (Assets); not undoable  
  `{"asset": id, "edge"?: 16..=1920 (the longer side at most; default 128)}`
- `asset.saveFrame` — Save Frame as File (Assets); not undoable  
  `{"asset": id, "seconds": f64, "path": "….png"}`
- `asset.frame` — Get Asset Frame (Assets); not undoable  
  `{"asset": id (a video, or a picture: placed on the disc's frame as a still clip shows it), "seconds": f64, "bright"?: bool, "poster"?: bool, "bars"?: bool, "title"?: "4:3" | "16:9" (on a DVD: the whole frame of a title of that shape, as a video thumbnail shows it), "width"?: n, "height"?: n (the frame to fit it in, with bands), "wait"?: bool (default true; false: when not open yet, opens it in the background and returns {"pending": true})}`
- `asset.transcodeStatus` — Asset Transcode Status (Assets); not undoable  
  `{"output"?: "folder" | "iso" | "ddp", "path"?: string, "projectCache"?: bool (as build.start's)} → {"assets": [{"asset": id, "status", "madeAgain": bool ("untranscoded" only as the build takes away the HD video that cache has of it, over its bit rate, and encodes it again in its place: a build's room counts none of it), "otherKind": bool (transcoded for the other kind of disc: in the saved project's cache for it, or located), "fits", "fitsDvd", "fitsBluray", "dvdReason", "soundReason": {"code": "dolbyDigitalChanges", "message", "timecode", "from", "to": {"channels": "2.0" | "5.1" | "1+1"…, "kbps", "sampleRate"}} | null (why its Dolby Digital is converted rather than going on as it is: it changes its form where a title plays it, first at that time of the file)}], "takenOutBytes": n (what that build makes in its cache and is not there yet, but for the titles a Blu-ray encodes itself: what it takes out of the videos that go on a DVD as they are, the videos it converts for a DVD (each whole and once) and joins for its titles, the sound it converts, joins, cuts, moves and takes out of its files, and the moving menus; 0 without "path")}`

## 25.5 Timelines (`timeline`)

- `timeline.import` — Import as Timeline (File ▸ Import)  
  `{"paths": [string] (videos, or sounds: a sound's timeline has no video and the sound on audio track 1, and plays black, or pictures: a picture's timeline has one still clip), "stillSeconds"?: number (a picture's still clip, 6 when left out)} → {"assets": [id], "timelines": [id], "soundLeftOut"?, "soundAsItIs"?, "soundStreamsLeftOut"?, "subtitlesLeftOut"? (as timeline.create gives), "programs"? (as asset.import gives)}`
- `timeline.create` — Create Timeline (Timeline)  
  `{"asset"?: id (left out: an empty timeline; a sound: no video and the sound on audio track 1, which plays black; a picture: one still clip), "name"?: string, "stillSeconds"?: number (a picture's still clip, 6 when left out)} → {"timeline", "soundLeftOut"?: [string] (sound of the video that no disc takes and DiscCraft cannot decode, such as Dolby TrueHD: it has no track), "soundAsItIs"?: [string] (DTS: its track goes on the disc as it is and is not heard before), "soundStreamsLeftOut"?: [number] (the video's sound streams past the 8 audio tracks a timeline has, 0 = its first: they get no track), "subtitlesLeftOut"?: [{"format", "language", "why"}] (subtitle tracks of the video that the timeline did not get: "format" for one that is not read, such as WebVTT in an MP4, "nothing" for an empty or damaged one, "full" past 32), "unreadCharacters"?: number (characters of its subtitles that have no text, such as those a Japanese broadcaster sends as drawings: each is written as 〓)}`
- `timeline.addChapter` — Add Chapter (Timeline); C  
  `{"timeline": id, "timecode"?: "HH:MM:SS;FF", "time"?: ticks, "name"?: string, "apart"?: bool (true: 0.4 seconds or more from the other chapters, as Encore adds one: on a GOP, the next one when that is nearer; elsewhere, 0.4 seconds after the chapter before or before the one after, when nearer than that; none where that too is nearer)}`
- `timeline.appendVideo` — Add Video Clip (Timeline)  
  `{"timeline": id, "asset": id (a video, or a picture: a still clip), "stillSeconds"?: number (a still clip's length, 6 when left out)} → {"clip", "chapter", "audioTrack": number or null, "time", "timecode", "soundLeftOut"?, "soundAsItIs"?, "soundStreamsLeftOut"?, "subtitlesLeftOut"? (as timeline.create gives), "soundNotJoined"?: true (its sound or that of the clips before is DTS, and the other is not)}`
- `timeline.removeVideo` — Delete Video Clip (Timeline)  
  `{"timeline": id, "clip": index (1 = the second clip), "ripple"?: bool (false: its place is left empty)}`
- `timeline.trimVideo` — Trim Video Clip (Timeline)  
  `{"timeline": id, "clip": index (0 on a timeline of sound alone, for the black kept at its end), "edge": "in" | "out", "timecode"?: "HH:MM:SS;FF", "time"?: ticks} → {"start", "end": frames of the file or null (to its end), "endGap"?: frames (the out edge of the last clip with black kept after it, a shorter file having been put in its place: the end of that black, which a time before the clip's own end takes off)}`
- `timeline.moveVideo` — Move Video Clip (Timeline)  
  `{"timeline": id, "clip": index, "timecode"?: "HH:MM:SS;FF", "time"?: ticks}`
- `timeline.clips` — List Video Clips; not undoable  
  `{"timeline": id} → {"clips": [{"asset", "start", "duration", "sourceStart", "still"?: true (a still clip: a picture), "scale"?: "scaleAndMatte" | "scaleAndCrop" | "noScale"}], "duration" (the timeline's: its clips, or to the end of its sound when that goes on past them, which plays over black), "endGap"?: frames (the black the timeline keeps after its last clip, a shorter file having been put in its place)}`
- `timeline.stepGop` — Step to GOP; not undoable  
  `{"timeline": id, "timecode"?: "HH:MM:SS;FF", "time"?: ticks, "forward"?: bool (false: the previous GOP)} → {"time": ticks or null (no GOP to go to: forward from the last GOP, back from the start, in a clip whose GOPs are not known (H.264, a file converted from another rate), in the empty stretch in front of a clip, past the end of the video; the Monitor's playhead stays)}`
- `timeline.removeChapter` — Delete Chapter (Timeline)  
  `{"timeline": id, "chapter": index}`
- `timeline.moveChapter` — Move Chapter (Timeline)  
  `{"timeline": id, "chapter": index, "timecode"?: "HH:MM:SS;FF", "time"?: ticks}`
- `timeline.renameChapter` — Rename Chapter (Timeline)  
  `{"timeline": id, "chapter": index, "name": string}`
- `timeline.setPosterFrame` — Set Poster Frame (Timeline)  
  `{"timeline": id, "chapter": index, "time"?: ticks | null, "timecode"?: string}`
- `timeline.setChapterEndAction` — Set Chapter End Action (Timeline)  
  `{"timeline": id, "chapter": index, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `timeline.setChapterOverride` — Set Chapter Override (Timeline)  
  `{"timeline": id, "chapter": index, "target": Link | null, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `timeline.setEndAction` — Set End Action (Timeline)  
  `{"timeline": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `timeline.setParentalLevel` — Set Parental Level (Timeline)  
  `{"timeline": id, "level": null (the disc's level) | 0 (none) | 1-8}`
- `timeline.setParentalAlternative` — Set If Not Allowed (Timeline)  
  `{"timeline": id, "target": Link (not set: stop)}`
- `timeline.setParentalChapter` — Set Chapter Parental Alternative (Timeline)  
  `{"timeline": id, "chapter": from 0 (the chapter's number - 1), "level": 2-8 (players below this level play the alternative) | null (no alternative), "asset"?: id (the alternative video; needed with level)}`
- `timeline.setMenuRemote` — Set Remote Menu (Timeline)  
  `{"timeline": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `timeline.setPopupMenu` — Set Pop-up Menu (Timeline)  
  `{"timeline": id, "menu": id | null}`
- `timeline.list` — List Timelines (Timeline); not undoable  
  `{}`
- `timeline.addAudioTrack` — Add Audio Track (Timeline)  
  `{"timeline": id, "asset": id, "language"?: string, "stream"?: number (the file's sound stream, 0 = its first)}`
- `timeline.addSubtitleTrack` — Add Subtitle Track (Timeline)  
  `{"timeline": id, "asset": id (.srt), "language"?: string (without it, the one at the end of the file's name, as in movie.en.srt or movie.jpn.srt; a VobSub's own), "stream"?: number (a VobSub's language, 0 = the file's first; without it every language of the file becomes a track), "justify"?: "left" | "center" | "right", "frame"?: [left, top, right, bottom] (0 to 10000), "align"?: 0-100 (from the top) | null (the bottom) (the side, the text frame and the place of the file's text subtitles that have no place of their own, kept in the project as the track's own; the import dialog gives Encore's, left, [1000, 1000, 9000, 9000] and the bottom)} → {"track", "tracks"}`
- `timeline.duplicateSubtitleTrack` — Duplicate Track (Edit)  
  `{"timeline": id, "track": index} → {"track"} (a copy of the subtitle track, its file, language, colour group and clips, after the last one)`
- `timeline.importSourceChapters` — Source Chapters to Chapter Points (Timeline)  
  `{"timeline": id, "replace"?: bool (replaces the chapter points there are)} → {"added", "skipped"} (the chapters in an mkv or mp4)`
- `timeline.importSourceSubtitles` — Subtitles in the Video to Subtitle Tracks (Timeline)  
  `{"timeline": id} → {"added", "extended", "there", "skipped", "subtitlesLeftOut"?, "unreadCharacters"? (as timeline.create gives)} (the subtitles in the files of all the clips: an mkv's, an mp4 / mov's text and VobSub tracks, a television recording's DVB subtitles, teletext and ARIB captions, and a Blu-ray clip's PGS, are taken out to .srt / .sup / .idx in '<project>.subtitles' and added as subtitle tracks, one for each language; a track that has some of them from before is extended, and one that has them all is left as it is (there); a DVD draws PGS in its four colours, a Blu-ray makes VobSub PGS)`
- `timeline.importFilmCraftMarkers` — FilmCraft Markers to Chapters (Timeline)  
  `{"timeline": id, "path": string (.fcproj), "sequence"?: string, "all"?: bool}`
- `timeline.setSubtitleColors` — Set Timeline Color Set (Timeline)  
  `{"timeline": id, "groups": [{"fill": [r, g, b], "fillOpacity"?: 0-100, "stroke": [r, g, b], "strokeOpacity"?: 0-100, "antialias"?: [r, g, b], "antialiasOpacity"?: 0-100} x 3] | null (the project's Timeline Default), "timelineDefault"?: bool (the groups become the project's Timeline Default, which every timeline and slideshow without a set of its own shows, and this one goes on it)}`
- `timeline.setSubtitleGroup` — Set Subtitle Track Color Group (Timeline)  
  `{"timeline": id, "track": index, "group": 1-3}`
- `timeline.removeSubtitleTrack` — Delete Subtitle Track (Timeline)  
  `{"timeline": id, "track": index}`
- `timeline.setAspect` — Set Timeline Aspect Ratio (Timeline)  
  `{"timeline": id, "aspect": "4:3" | "16:9" | null (the disc's)}`
- `timeline.setOverride` — Set Override (Timeline)  
  `{"timeline": id, "target": Link | null, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `timeline.setUserOps` — Set User Operations (Timeline)  
  `{"timeline": id, "prohibited": ["fastForward", ...]}`
- `timeline.trimAudio` — Trim Audio Clip (Timeline)  
  `{"timeline": id, "track": index, "clip"?: number (0 = the first clip), "edge": "in" | "out", "timecode"?: "HH:MM:SS;FF", "time"?: ticks} → {"start", "trimStart", "trimEnd": frames of the file or null (to its end), "endGap"?: frames (the black the clip keeps after its sound, a shorter file having been put in its place: the out edge is the end of that black, which a time in it or past it leaves as it is, and a time in the sound takes off)}`
- `timeline.moveAudio` — Move Audio Clip (Timeline)  
  `{"timeline": id, "track": index, "clip"?: number (0 = the first clip), "timecode"?: "HH:MM:SS;FF", "time"?: ticks}`
- `timeline.setAudioStream` — Set Audio Track Stream (Timeline)  
  `{"timeline": id, "track": index, "stream": number (the file's sound stream, 0 = its first)}`
- `timeline.setTrackLanguage` — Set Track Language (Timeline)  
  `{"timeline": id, "kind": "audio"|"subtitle", "track": index, "language": "ja" (ISO 639-1, or "")}`
- `timeline.addAudioClip` — Add Audio Clip (Timeline)  
  `{"timeline": id, "track": index, "asset": id, "timecode"?: "HH:MM:SS;FF", "time"?: ticks (left out: after the last clip)}`
- `timeline.removeAudioClip` — Delete Audio Clip (Timeline)  
  `{"timeline": id, "track": index, "clip": number (0 = the first clip)}`
- `timeline.removeAudioTrack` — Delete Audio Track (Timeline)  
  `{"timeline": id, "track": index}`
- `timeline.setStillScale` — Set Still Clip Scale  
  `{"timeline": id, "clip": index (a still clip), "scale": "scaleAndMatte" | "scaleAndCrop" | "noScale"}`
- `timeline.importBluray` — Import from Blu-ray (File ▸ Import)  
  `{"path": string, "playlist"?: number (default: the longest), "name"?: string, "subtitlesLater"?: bool (true: the subtitles, the DTS sound and the Dolby Digital of Dolby TrueHD sound are not taken out but returned as subtitleJobs)} → {"timeline", "playlist", "clips", "chapters", "audioTracks", "audioLeftOut": [string], "subtitleTracks", "subtitlesLeftOut": [string], "subtitleJobs": [job], "assets": [id], "existing": bool (a timeline of the same clips was there already)}`
- `timeline.addBluraySubtitle` — Blu-ray Subtitles to Subtitle Tracks (Timeline)  
  `{"job": job (one of subtitleJobs, after it is taken out)} → {"asset", "track", "kind": "subtitle" | "audio"}`
- `timeline.clearClips` — Clear Timeline Objects (Edit)  
  `{"timeline": id, "clips": [clip] (each {"kind": "video", "clip": number} (0 the first video clip), {"kind": "audio", "track": number, "clip": number} (as timeline.removeAudioClip numbers it) or {"kind": "subtitle", "track": number, "cue": number} (as subtitle.removeCue numbers it on that track), and chapter points chosen with them, {"kind": "chapter", "chapter": number} (0 the first))} → {}. Each clip goes as Edit ▸ Clear takes one: a video clip leaves its place empty (the last one too: the video track is left empty), an audio track whose every clip goes stays, empty; each chapter point goes but the first, which stays (Encore)`
- `timeline.rippleDeleteClips` — Ripple Delete (Edit)  
  `{"timeline": id, "clips": [clip] (as timeline.clearClips)} → {}. Each track closes up on its own: the clips after a removed one on its track move up by its length (a video clip as timeline.removeVideo with "ripple" moves the rest, the subtitles of a subtitle clip's track, the clips of an audio clip's track); each chapter point among them goes but the first, and the others stay where they are (Encore)`
- `timeline.moveClips` — Move Clips (Timeline)  
  `{"timeline": id, "clips": [clip] (as timeline.clearClips; the chapter points among them alone are moved too), "by": ticks (later when more than 0, by whole frames)} → {"by": ticks (as far as they all went: they stay together, and stop before the timeline's start and at a clip that is not moved)}. A chapter point among them that a moved video clip does not take along goes as far, to the GOP start at or before it as timeline.moveChapter puts it; the first stays at the start (Encore)`
- `timeline.trimClips` — Trim Clips (Timeline)  
  `{"timeline": id, "clips": [clip] (as timeline.clearClips; a chapter point among them is left), "edge": "in" | "out", "by": ticks (later when more than 0, by whole frames)} → {}. That edge of each clip goes that far, or as far as its own trim lets it (a video clip's to a GOP start, as timeline.trimVideo)`

## 25.6 Subtitles (`subtitle`)

- `subtitle.cues` — List Subtitles (Timeline); not undoable  
  `{"asset": id, "timeline"?: id, "track"?: index (the times on that timeline, whose clips may have been trimmed or moved; left out: the file's own)} → {"cues": [{"cue", "start", "end", "text", …}], "edited", "pictures"?: true (a disc's subtitle pictures, a .sup or a VobSub's .idx: each picture's number and times, with no text)}`
- `subtitle.addCue` — Add Subtitle (Timeline)  
  `{"asset": id, "start": ticks, "end"?: ticks, "text"?: string, "group"?: 1-3, "stroke"?: "none" | "thin" | "medium" | "thick" | "extraThick", "align"?: 0-100, "justify"?: "left" | "center" | "right" | null (left out: left, as Encore adds one; null: center), "frame"?: [left, top, right, bottom] (the text frame in hundredths of a percent of the picture, 0-10000, at least 200 wide and high) | null (left out: the title-safe area [1000, 1000, 9000, 9000], as Encore adds one; null: the subtitle area of subtitle files), "image"?: {"path", "area", "colors"} (a picture subtitle's, as subtitle.cues lists it), "timeline"?: id, "track"?: index (the times are those on that timeline; left out: the file's own; a track whose file another track shows too gets a copy of its own first, the answer's "asset")}`
- `subtitle.setCue` — Change Subtitle (Timeline)  
  `{"asset": id, "cue": index, "start"?: ticks, "end"?: ticks, "text"?: string, "group"?: 1-3 | null, "stroke"?: "none" | "thin" | "medium" | "thick" | "extraThick" | null, "align"?: 0-100 | null, "justify"?: "left" | "center" | "right" | null, "frame"?: [left, top, right, bottom] (the text frame in hundredths of a percent of the picture, 0-10000, at least 200 wide and high) | null (null: the subtitle area of subtitle files), "timeline"?: id, "track"?: index (the times are those on that timeline; left out: the file's own; a track whose file another track shows too gets a copy of its own first, the answer's "asset")}`
- `subtitle.placeCues` — Change Subtitle Times (Timeline)  
  `{"asset": id, "timeline": id, "track": index, "cues": [{"cue": index, "start": ticks, "end": ticks}] (subtitles as subtitle.cues numbers them, and where each is to be on the timeline)} → {"cues": [index] (each one's number afterwards, in the order given), "asset"}; or of several tracks of the timeline at once: {"timeline": id, "tracks": [{"asset": id, "track": index, "cues": [...]}]} → {"tracks": [{"cues": [index], "asset"}]} (in the order given; all of them or none, one undo step). They go there all at once, past other subtitles too, as Encore's Subtitle Clip sheet puts them (its Duration, In-Point and Out-Point); refused when one would start before zero, end before it starts, or overlap another subtitle where they all are then (a track whose file another track shows too gets a copy of its own first, the answer's "asset")`
- `subtitle.removeCue` — Delete Subtitle (Timeline)  
  `{"asset": id, "cue": index, "ripple"?: bool (Ripple Delete: the subtitles the track shows after it move up by its length on the timeline; needs "timeline" and "track"), "timeline"?: id, "track"?: index (a track whose file another track shows too gets a copy of its own first, the answer's "asset"; left out: the file's subtitles on every track)}`
- `subtitle.importToTrack` — Import Subtitles into Track (Timeline)  
  `{"timeline": id, "track": index, "asset": id (the subtitle file read, as asset.import gives it), "justify"?: "left" | "center" | "right", "frame"?: [left, top, right, bottom] (0 to 10000), "align"?: 0-100 (from the top) | null (the bottom) (the place of the file's text subtitles that have none of their own, as timeline.addSubtitleTrack gives it)} → {"added", "removed", "asset"} (the file's subtitles go on the track at their times on the timeline, as Encore imports into a track that is there: each subtitle of the track that overlaps one of them goes, the others stay; a track whose file another track shows too gets a copy of its own first, the answer's "asset")`
- `subtitle.readImageScript` — Read Image Script (Timeline); not undoable  
  `{"path": string, "fab"?: bool (a FAB image script), "folder"?: string (a FAB script's pictures; default: the script's folder)}`
- `subtitle.importImageScript` — Import Subtitles (Image Script) (Timeline)  
  `{"path": string, "fab"?: bool, "folder"?: string, "background"?: "#rrggbb", "fill"?: "#rrggbb", "outline"?: "#rrggbb" (default: #ffffff, #ff0000 and #000000, the colors Encore's Map Colors starts with), "offset"?: ticks (Relative: added to every timecode), "skip"?: bool (Encore's Skip All: a subtitle whose picture is not found, or that starts before the one before it ends, is left out; without it the script is refused)}`
- `subtitle.exportSrt` — Export Subtitles (Timeline); not undoable  
  `{"asset": id, "path": string (.txt: Encore's text script, otherwise SRT), "timeline"?: id, "track"?: index (the subtitles as that timeline shows them; left out: as the file has them)}`
- `subtitle.fixGaps` — Fix Gaps (Timeline)  
  `{"timeline": id, "track": index} → {"fixed": number (gaps of the track made five frames or more), "left": number (gaps still less: a clip beside them would be shorter than 12 frames), "asset": id (the subtitles changed: a track whose file another track shows too gets a copy of its own first)}. Each gap under five frames: the earlier clip ends half the frames it lacks sooner (rounded down), the later one starts the rest later, each only if it stays 12 frames or longer. Only a Blu-ray title whose frame is not 720x480 (HD, PAL) needs the gaps`

## 25.7 Subtitle color sets (`colorset`)

- `colorset.save` — Save Subtitle Color Set As (Timeline)  
  `{"name": string, "timeline"?: id, "slideshow"?: id} (the colours kept as a named set of the project, which the timeline or slideshow goes on)`
- `colorset.apply` — Apply Subtitle Color Set (Timeline)  
  `{"name": string, "timeline"?: id, "slideshow"?: id} (the timeline or slideshow goes on the project's named set, which every timeline and slideshow on it shares)`
- `colorset.delete` — Delete Subtitle Color Set (Timeline)  
  `{"name": string} (the timelines and slideshows on it go to the Timeline Default)`
- `colorset.export` — Export Subtitle Color Set (Timeline); not undoable  
  `{"timeline"?: id, "slideshow"?: id, "path": string, "name"?: string (the set's name in an Encore file)} (an Encore colour set file, .cs; DiscCraft's own when the path ends in .dccolors)`
- `colorset.import` — Import Subtitle Color Set (Timeline)  
  `{"timeline"?: id, "slideshow"?: id, "path": string, "reserved"?: [string]} (an Encore colour set file, .cs, or DiscCraft's own, .dccolors; "reserved": names no set is kept under, taken as a set's are: the window's name of the Timeline Default; the set is kept under the file's name without its extension when that is free, and the timeline or slideshow goes on it; else it takes the colours as its own) -> {"name": that name, "saved": bool, "taken": bool (a set has that name already)}`

## 25.8 Slideshows (`slideshow`)

- `slideshow.import` — Import as Slideshow (File ▸ Import)  
  `{"paths": [string]}`
- `slideshow.create` — Create Slideshow (Slideshow)  
  `{"name"?: string, "slideSeconds"?: number, "assets"?: [id] (what the Project panel has chosen, as Encore's New ▸ Slideshow: the pictures become the slides and the sounds the audio, each in the order of their names, other kinds are left out, and the show is named after the first picture, else the first sound)}`
- `slideshow.addSlide` — Add Slide (Slideshow)  
  `{"slideshow": id, "asset": id, "seconds"?: number}`
- `slideshow.addSlides` — Add Slides (Slideshow)  
  `{"slideshow": id, "assets": [id] (pictures, added in this order), "before"?: index (the gap they go to: before the slide at it; without it, the end), "seconds"?: number}`
- `slideshow.setSlideDuration` — Set Slide Duration (Slideshow)  
  `{"slideshow": id, "slide": index, "seconds"?: number, "timecode"?: string, "time"?: ticks}`
- `slideshow.setSlideScale` — Set Slide Scale (Slideshow)  
  `{"slideshow": id, "slide": index, "scale": "scaleAndMatte" | "scaleAndCrop" | "noScale"}`
- `slideshow.setSlideSubtitle` — Create Slide Subtitle (Slideshow)  
  `{"slideshow": id, "slide": index, "on"?: bool, "name"?: bool, "description"?: bool, "stroke"?: "none" | "thin" | "medium" | "thick" | "extraThick", "align"?: 0-100, "group"?: 1-3}`
- `slideshow.setSlideText` — Set Slide Name and Description (Slideshow)  
  `{"slideshow": id, "slide": index, "name"?: string, "description"?: string}`
- `slideshow.setSlideTransition` — Set Slide Transition (Slideshow)  
  `{"slideshow": id, "slide": index, "kind": "none" | "crossDissolve" | "dipToBlack" | "wipe" | "gradientWipe" | "clockWipe" | "zoom" | "push" | "slide" | "pageTurn" | "crossStretch" | "stretch" | "stretchIn" | "stretchOut" | "stretchOver" | "cubeSpin" | "tumbleAway" | "irisRound" | null, "seconds"?: number, "timecode"?: string, "time"?: ticks, "direction"?: "westToEast" | "eastToWest" | "northToSouth" | "southToNorth" | "northwestToSoutheast" | "northeastToSouthwest" | "southeastToNorthwest" | "southwestToNortheast", "reverse"?: bool, "borderWidth"?: 0-1000 (pixels), "borderColor"?: [r, g, b], "antiAliasing"?: "off" | "low" | "medium" | "high", "position"?: [x, y] (0-10000 pixels of the frame; Zoom's and Iris Round's centre)}`
- `slideshow.setTransition` — Set Slideshow Transition (Slideshow)  
  `{"slideshow": id, "kind"?: "none" | "crossDissolve" | "dipToBlack" | "wipe" | "gradientWipe" | "clockWipe" | "zoom" | "push" | "slide" | "pageTurn" | "crossStretch" | "stretch" | "stretchIn" | "stretchOut" | "stretchOver" | "cubeSpin" | "tumbleAway" | "irisRound", "seconds"?: number, "timecode"?: string, "time"?: ticks, "direction"?: "westToEast" | "eastToWest" | "northToSouth" | "southToNorth" | "northwestToSoutheast" | "northeastToSouthwest" | "southeastToNorthwest" | "southwestToNortheast", "reverse"?: bool, "borderWidth"?: 0-1000 (pixels), "borderColor"?: [r, g, b], "antiAliasing"?: "off" | "low" | "medium" | "high", "position"?: [x, y] (0-10000 pixels of the frame; Zoom's and Iris Round's centre)}`
- `slideshow.setSubtitleColors` — Set Slideshow Subtitle Color Set (Slideshow)  
  `{"slideshow": id, "groups": [{"fill": [r, g, b], "fillOpacity"?: 0-100, "stroke": [r, g, b], "strokeOpacity"?: 0-100, "antialias"?: [r, g, b], "antialiasOpacity"?: 0-100} x 3] | null (the project's Timeline Default), "timelineDefault"?: bool (the groups become the project's Timeline Default, which every timeline and slideshow without a set of its own shows, and this one goes on it)}`
- `slideshow.setSlideEffect` — Set Slide Pan and Zoom (Slideshow)  
  `{"slideshow": id, "slide": index, "on"?: bool, "pan"?: "none" | "left" | "right" | "up" | "down" | "northwestToSoutheast" | "northeastToSouthwest" | "southeastToNorthwest" | "southwestToNortheast" | "northToCenter" | "eastToCenter" | "southToCenter" | "westToCenter" | "northwestToCenter" | "northeastToCenter" | "southeastToCenter" | "southwestToCenter", "zoom"?: "in" | "out" | "none"}`
- `slideshow.pasteAttributes` — Paste Attributes (Slideshow)  
  `{"slideshow": id, "slides": [index], "transition": {"kind": "none" | "crossDissolve" | "dipToBlack" | "wipe" | "gradientWipe" | "clockWipe" | "zoom" | "push" | "slide" | "pageTurn" | "crossStretch" | "stretch" | "stretchIn" | "stretchOut" | "stretchOver" | "cubeSpin" | "tumbleAway" | "irisRound", "seconds"?: number, "timecode"?: string, "time"?: ticks} | null (null: the slideshow's), "transitionOptions"?: {"direction"?, "reverse"?, "borderWidth"?, "borderColor"?, "antiAliasing"?, "position"?} (as setSlideTransition's; left out, or each one left out: the first), "panZoom": bool, "pan"?: "none" | "left" | "right" | "up" | "down" | "northwestToSoutheast" | "northeastToSouthwest" | "southeastToNorthwest" | "southwestToNortheast" | "northToCenter" | "eastToCenter" | "southToCenter" | "westToCenter" | "northwestToCenter" | "northeastToCenter" | "southeastToCenter" | "southwestToCenter", "zoom"?: "in" | "out" | "none"}`
- `slideshow.setRandomPanZoom` — Set Slideshow Random Pan and Zoom (Slideshow)  
  `{"slideshow": id, "on": bool, "seed"?: number (the same seed, the same picks; without it, new ones each time)}`
- `slideshow.setManualAdvance` — Set Slideshow Manual Advance (Slideshow)  
  `{"slideshow": id, "manual": bool, "slide"?: index (that slide only; without it, the whole slideshow)}`
- `slideshow.setDefaultDuration` — Set Slideshow Slide Duration (Slideshow)  
  `{"slideshow": id, "seconds"?: number, "timecode"?: string, "time"?: ticks}`
- `slideshow.removeSlide` — Delete Slide (Slideshow)  
  `{"slideshow": id, "slide": index}`
- `slideshow.removeSlides` — Remove Slides (Slideshow)  
  `{"slideshow": id, "slides": [index]}`
- `slideshow.moveSlides` — Reorder Slides (Slideshow)  
  `{"slideshow": id, "slides": [index], "before": index}`
- `slideshow.setAudio` — Set Audio (Slideshow)  
  `{"slideshow": id, "asset"?: id | null}`
- `slideshow.addAudioClip` — Add Slideshow Audio (Slideshow)  
  `{"slideshow": id, "asset": id}`
- `slideshow.removeAudioClip` — Delete Slideshow Audio (Slideshow)  
  `{"slideshow": id, "index": n}`
- `slideshow.setAudioOptions` — Slideshow Audio Settings (Slideshow)  
  `{"slideshow": id, "loop"?: bool, "fit"?: bool}`
- `slideshow.setParentalLevel` — Set Parental Level (Slideshow)  
  `{"slideshow": id, "level": null (the disc's level) | 0 (none) | 1-8}`
- `slideshow.setEndAction` — Set End Action (Slideshow)  
  `{"slideshow": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `slideshow.setOverride` — Set Override (Slideshow)  
  `{"slideshow": id, "target"?: Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null} (where to go when the title the end action plays is over)`
- `slideshow.setMenuRemote` — Set Remote Menu (Slideshow)  
  `{"slideshow": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null} (DVD; "lastMenu" unless it is set)`
- `slideshow.setUserOps` — Set User Operations (Slideshow)  
  `{"slideshow": id, "prohibited": [op]}`
- `slideshow.list` — List Slideshows (Slideshow); not undoable  
  `{}`
- `slideshow.renderStatus` — Slideshow Render Status (File ▸ Render); not undoable  
  `{"output"?: "folder" | "iso" | "ddp", "path"?: string, "projectCache"?: bool (as build.start's)} → {"slideshows": [{"slideshow": id, "rendered": bool (in that build's cache for the show as it is now: File ▸ Render ▸ Slideshow, or a build; false without "path"), "slides": [bool] (each slide's tile: its Pan & Zoom and the transitions into and out of it rendered there)}]}`

## 25.9 Playlists (`playlist`)

- `playlist.create` — Create Playlist (Playlist)  
  `{"name"?: string, "items"?: [id]}`
- `playlist.addItem` — Add Item (Playlist)  
  `{"playlist": id, "timeline"?: id, "chapter"?: index (the timeline's chapter to play from, from 0), "slideshow"?: id, "chapterPlaylist"?: id, "entry"?: index (the chapter playlist's item to play from, from 0), "target"?: Link, "at"?: index, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `playlist.moveItem` — Move Item (Playlist)  
  `{"playlist": id, "from": index, "to": index}`
- `playlist.removeItem` — Delete Item (Playlist)  
  `{"playlist": id, "item": index}`
- `playlist.setEndAction` — Set End Action (Playlist)  
  `{"playlist": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `playlist.list` — List Playlists (Playlist); not undoable  
  `{}`

## 25.10 Chapter playlists (`chapterplaylist`)

- `chapterplaylist.create` — Create Chapter Playlist (Chapter Playlist)  
  `{"timeline": id, "name"?: string, "chapters"?: [index]}`
- `chapterplaylist.addChapter` — Add Chapter (Chapter Playlist)  
  `{"chapterPlaylist": id, "chapter": index | "chapters": [index, ...], "at"?: index} → {"entry", "entries"} (chapters: in one step, in this order)`
- `chapterplaylist.removeEntry` — Delete Entry (Chapter Playlist)  
  `{"chapterPlaylist": id, "entry": index}`
- `chapterplaylist.moveEntry` — Move Entry (Chapter Playlist)  
  `{"chapterPlaylist": id, "from": index, "to": index}`
- `chapterplaylist.setParentalLevel` — Set Parental Level (Chapter Playlist)  
  `{"chapterPlaylist": id, "level": null (the disc's level) | 0 (none) | 1-8}`
- `chapterplaylist.setEndAction` — Set End Action (Chapter Playlist)  
  `{"chapterPlaylist": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `chapterplaylist.setOverride` — Set Override (Chapter Playlist)  
  `{"chapterPlaylist": id, "target"?: Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `chapterplaylist.setOrder` — Set Playback Type (Chapter Playlist)  
  `{"chapterPlaylist": id, "order": "sequential" | "random" | "shuffle"}`
- `chapterplaylist.setUserOps` — Set User Operations (Chapter Playlist)  
  `{"chapterPlaylist": id, "prohibited": [op]}`
- `chapterplaylist.list` — List Chapter Playlists (Chapter Playlist); not undoable  
  `{}`

## 25.11 Menus (`menu`)

- `menu.importBluray` — Import Blu-ray Menu (File ▸ Import)  
  `{"path": string, "subtitlesLater"?: bool (true: the subtitles, the DTS sound and the Dolby Digital of Dolby TrueHD sound are not taken out but returned as subtitleJobs), "beforeMenu"?: bool (true: what the disc plays before its menu comes in too, played first)} → {"menu", "buttons", "timelines": [id], "beforeMenu": [id], "leftOut": [string], "assets": [id], "subtitleTracks", "subtitlesLeftOut": [string], "subtitleJobs": [job]}`
- `menu.setAspect` — Set Menu Aspect Ratio (Menu)  
  `{"menu": id, "aspect": "4:3" | "16:9"}`
- `menu.setRichHighlights` — Change Rich Color Highlights (Menu)  
  `{"menu": id, "on": bool}`
- `menu.addPage` — Add New Page (Menu)  
  `{"menu": id, "spec"?: MenuSpec (its buttons go on the page)}`
- `menu.replace` — Replace Menu (Menu)  
  `{"menu": id, "path"?: "menu.psd", "preset"?: string, "spec"?: MenuSpec}`
- `menu.import` — Import as Menu (File ▸ Import)  
  `{"path": "menu.psd", "popup"?: bool, "pageOf"?: id}`
- `menu.fillChapterIndex` — Create Chapter Index (Menu)  
  `{"menu": id}`
- `menu.fillChapterIndexPages` — Create Multi-Page Chapter Index (Menu)  
  `{"menu": id}`
- `menu.applyPsd` — Apply PSD to Menu (Menu)  
  `{"menu": id, "path": "menu.psd"}`
- `menu.applyMotion` — Apply Motion to Menu (Menu)  
  `{"menu": id, "path": "menu.mp4"}`
- `menu.setUserOps` — Set Menu User Operations (Menu)  
  `{"menu": id, "prohibited": ["buttonSelect", ...]}`
- `menu.create` — Create Menu (Menu)  
  `{"name"?: string, "popup"?: bool}`
- `menu.setBackground` — Set Background (Menu)  
  `{"menu": id, "color"?: "#RRGGBB", "asset"?: id, "withoutBottomLayer"?: bool, "video"?: id, "seconds"?: 1..21600} (a menu made from a PSD keeps it over the video; "withoutBottomLayer": true with a PSD's "asset" draws it without its bottom layer, black in its place, as Encore leaves such a menu without its video)`
- `menu.setColors` — Set Colors (Menu)  
  `{"menu": id, "text"?: "#RRGGBB", "highlight"?: "#RRGGBB"}`
- `menu.addButton` — Add Button (Menu)  
  `{"menu": id, "label": string, "target"?: Link, "rect"?: {"x": int, "y": int, "w": int, "h": int}}`
- `menu.removeButton` — Delete Button (Menu)  
  `{"menu": id, "button": index}`
- `menu.setDefaultButton` — Set Default Button (Menu)  
  `{"menu": id, "button": index}`
- `menu.setOverride` — Set Menu Override (Menu)  
  `{"menu": id, "target": Link | null, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `menu.setPopup` — Set as Blu-ray Pop-up Menu (Menu)  
  `{"menu": id, "on": bool}`
- `menu.setPopupBackground` — Set Pop-up Background (Menu)  
  `{"menu": id, "timeline": id | null, "timecode"?: "00;00;10;00"}`
- `menu.setLoops` — Set Loop Count (Menu)  
  `{"menu": id, "loops": "once" | "forever" | 2..9999 | null}`
- `menu.setAnimateButtons` — Change Motion Buttons (Menu)  
  `{"menu": id, "on": bool}`
- `menu.setLoopPoint` — Set Loop Point (Menu)  
  `{"menu": id, "timecode": "00;00;02;00" | null}`
- `menu.setAudio` — Set Menu Audio (Menu)  
  `{"menu": id, "asset": id | null}`
- `menu.setEndAction` — Set Menu End Action (Menu)  
  `{"menu": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `menu.setDuration` — Set Menu Duration (Menu)  
  `{"menu": id, "seconds": 1..64800 | null}`
- `menu.setColorSet` — Set Menu Color Set (Menu)  
  `{"menu": id, "group": 1..2 (3 only on a menu that has a button in group 3, made before), "selected"?: "#RRGGBB", "activated"?: "#RRGGBB"}`
- `menu.setButtonOffset` — Set Button Number Offset (Menu)  
  `{"menu": id, "offset": 0..35}`
- `menu.setAutoRoute` — Route Buttons Automatically (Menu)  
  `{"menu": id, "on": bool}`
- `menu.list` — List Menus (Menu); not undoable  
  `{}`
- `menu.replaceColorSet` — Replace Menu Color Set (Menu)  
  `{"menu": id, "colorSet": {"groups": [{"selected": [r, g, b], "activated": [r, g, b], "selectedOpacity"?: 0..100, "activatedOpacity"?: 0..100, "sameActivated"?: bool, "more"?: [{"selected": [r, g, b], "selectedOpacity"?: 0..100, "activated": [r, g, b], "activatedOpacity"?: 0..100} x 2]} x 2 (Encore's; the menu keeps its third, or x 3 to change it on a menu that has a button in group 3, made before)], "normal"?: {"color": [r, g, b], "opacity": 0..100}, "normalMore"?: [{"color": [r, g, b], "opacity": 0..100} x 2]} | null (automatic), "menuDefault"?: bool (on the project's Menu Default, which "colorSet" becomes for every menu on it; without "colorSet" the menu takes it), "colorSetName"?: string (on that named set of the project, shared the same way; not with "menuDefault")}`
- `menu.addText` — Add Text (Menu)  
  `{"menu": id, "text": string, "x": n, "y": n, "size"?: 8..200, "color"?: "#RRGGBB", "vertical"?: bool (vertical text), "boxWidth"?: 16..4096 (paragraph text's width), "font"?: string | null, "fontStyle"?: string | null, and the character settings of menu.setText (bold, align, tracking, …)}`
- `menu.placeText` — Place Text (Menu)  
  `{"menu": id, "text": MenuText (a text object as a project keeps it: a Library text item), "x"?: n, "y"?: n (its top left corner; else its own)}`
- `menu.setText` — Change Text (Menu)  
  `{"menu": id, "index": n, "text"?: string, "x"?: n, "y"?: n, "size"?: 8..200, "color"?: "#RRGGBB" | null, "font"?: string | null, "fontStyle"?: string | null, "bold"?: bool, "italic"?: bool, "underline"?: bool, "strikethrough"?: bool, "caps"?: "normal" | "all" | "small", "align"?: "left" | "center" | "right" | "justify", "tracking"?: -1000..1000, "linePitch"?: 1..1000 | null (auto, 120 % of the size), "leading"?: -100..200, "kerning"?: true (metrics) | false | -1000..1000 (1/1000 em), "baseline"?: -100..100, "verticalScale"?: 1..1000, "horizontalScale"?: 1..1000, "script"?: "normal" | "superscript" | "subscript", "antialias"?: "none" | "crisp" | "strong" | "smooth" | "sharp", "tsume"?: 0..100, "mojikumi"?: "none" | "punctuationHalf" | "lineEndHalf" | "lineEndFull" | "punctuationFull", "kinsoku"?: "none" | "weak" | "strong", "kinsokuMethod"?: "pushInFirst" | "pushOutFirst" | "pushOutOnly", "hangingPunctuation"?: bool, "vertical"?: bool, "boxWidth"?: 16..4096 | null, "boxHeight"?: 16..4096 | null (a paragraph text's height: the lines past it are not drawn), "from"?: n, "to"?: n (characters from..to of the text, counted in characters: size, color, font, fontStyle, bold, italic, underline, strikethrough, caps, tracking and baseline are set for them alone, null going back to the text's; the other fields for the whole text. Without them those fields are set for every character)}`
- `menu.setLabelFont` — Set Button Text Font (Menu)  
  `{"menu": id, "font": string | null}`
- `menu.removeText` — Delete Text (Menu)  
  `{"menu": id, "index": n}`
- `menu.threadText` — Thread Text (Menu)  
  `{"menu": id, "index": n (a horizontal paragraph text, or the last frame of a threaded text), "to"?: n (a paragraph text of its own: its text goes on at the end, on a line of its own; else a new frame of the same size), "x"?: n, "y"?: n (the new frame's top left corner; else to the right of the frame, or under it)}`
- `menu.unthreadText` — Remove Text Threading (Menu)  
  `{"menu": id, "index": n (any frame of the threaded text)} → {"removed": [n] (the empty frames that went, by their index before)}`
- `menu.setShadow` — Set Drop Shadow (Object)  
  `{"menu": id, "text" | "button" | "graphic": index, "shadow": {"color"?: "#RRGGBB", "opacity"?: 0..100, "angle"?: 0..359, "distance"?: 0..100, "size"?: 0..100, "spread"?: 0..100} | null}`
- `menu.applyStyle` — Apply Style (Object)  
  `{"menu": id, "text" | "button" | "graphic": index, "style": {"size"?, "color"?, "font"?, "fontStyle"?, "bold"?, … (the character settings of menu.setText), "shadow"?: {…} | null, "effects"?: {…} | null (an image's or a shape's layer effects)}}`
- `menu.styleOf` — Get Style (Object); not undoable  
  `{"menu": id, "text" | "button" | "graphic": index}`
- `menu.orient` — Flip / Rotate (Object)  
  `{"menu": id, "texts"?: [index], "buttons"?: [index], "graphics"?: [index], "flip"?: "horizontal" | "vertical", "rotate"?: 90 | 180 | 270}`
- `menu.setAngle` — Set Angle (Object)  
  `{"menu": id, "texts"?: [index], "graphics"?: [index], "buttons"?: [index], "degrees": number (clockwise, in steps of 0.1°)}`
- `menu.addGuide` — Add Guide (Menu)  
  `{"menu": id, "orientation": "horizontal" | "vertical", "position": n}`
- `menu.moveGuide` — Move Guide (Menu)  
  `{"menu": id, "index": n, "position": n}`
- `menu.removeGuide` — Delete Guide (Menu)  
  `{"menu": id, "index": n}`
- `menu.clearGuides` — Clear Guides (Menu)  
  `{"menu": id}`
- `menu.setLayer` — Set Layer Visibility / Lock (Menu)  
  `{"menu": id, "kind": "button" | "text" | "graphic", "index": n, "hidden"?: bool (not true for a button that draws a button set of the menu's PSD), "locked"?: bool}`
- `menu.setPsdLayerHidden` — Change Layer Visibility (Menu)  
  `{"menu": id, "layer"?: id (a layer of the menu's PSD by its PSD layer id: no button set, page group, or (=n) layer in a button set), "name"?: string (without "layer": the topmost such layer of that name), "hidden": bool} → {"layer": id}`
- `menu.setPsdLayerLocked` — Change Layer Lock (Menu)  
  `{"menu": id, "layer"?: id (a layer or group of the menu's PSD by its PSD layer id: no (=n) layer in a button set), "name"?: string (without "layer": the topmost such layer of that name), "locked": bool} → {"layer": id}`
- `menu.movePsdLayers` — Move (Menu)  
  `{"menu": id, "layers": [{"layer": id (a layer of the menu's PSD by its PSD layer id: no group, drawing something, not locked nor in a locked group (in a button set: by the set's lock only)), "x": n, "y": n, "width": n, "height": n (the box its own box is moved and stretched onto, in the PSD's pixels: 1 to 8192 a side, at most 16384 off the canvas's corner)}]} → {"layers": [id], "buttons": [index] (the buttons fitted to their sets again)}`
- `menu.scalePsdLayers` — Scale (Menu)  
  `{"menu": id, "layers": [{"layer": id (a layer of the menu's PSD by its PSD layer id: no group, drawing something, not locked nor in a locked group (in a button set: by the set's lock only)), "x": n, "y": n, "width": n, "height": n (the box its own box is moved and stretched onto, in the PSD's pixels: 1 to 8192 a side, at most 16384 off the canvas's corner)}]} → {"layers": [id], "buttons": [index] (the buttons fitted to their sets again)}`
- `menu.deletePsdLayers` — Clear Objects (Menu)  
  `{"menu": id, "layers": [id] (layers of the menu's PSD by their PSD layer ids: no group, drawing something, not its bottom layer, not all that a button set draws, not locked nor in a locked group (in a button set: by the set's lock only))} → {"layers": [id], "buttons": [index] (the buttons fitted to the layers left in their sets)}`
- `menu.convertPsdLayersToButtons` — Convert to Buttons (Menu)  
  `{"menu": id, "layers": [id] (layers of the menu's PSD by their PSD layer ids: in no button set nor (#) group, no group, (+) or (#) layer, not the locked bottom layer, not locked nor in a locked group (in a button set: by the set's lock only); hidden, (=n), (%), clipped ones and bases of clipped ones as Encore makes them)} → {"buttons": [index] (the new buttons, the lowest layer's first)}`
- `menu.convertPsdLayersToReplacementLayers` — Convert to Replacement Layers (Menu)  
  `{"menu": id, "layers": [id] (layers of the menu's PSD by their PSD layer ids: in a button set or not, no group, (+), (#) or (!) layer, no (=n) or (%) layer of a set, not the locked bottom layer, not locked nor in a locked group (in a button set: by the set's lock only))} → {"layers": [id]}`
- `menu.replacePsdLayer` — Replace (Menu)  
  `{"menu": id, "layer": id (a replacement layer of the menu's PSD by its PSD layer id: (!) in its name, or made one), "asset": id (a still)} → {"asset": id (the menu's PSD written again with it), "place": [x, y, w, h] (where the still is in the PSD)}`
- `menu.addImage` — Place Image (Menu)  
  `{"menu": id, "asset": id, "x"?: n, "y"?: n, "w"?: n, "h"?: n, "opacity"?: 1..100}`
- `menu.placePsdButton` — Place PSD Button (Library Button) (Menu)  
  `{"menu": id, "path": "button.psd", "x"?: n, "y"?: n (the PSD's top left goes there; both left out: down then across from the title-safe corner, clear of the buttons)} → {"graphic": index, "button": index}`
- `menu.addShape` — Place Shape (Menu)  
  `{"menu": id, "shape": "rectangle" | "roundedRectangle" | "ellipse", "color"?: "#RRGGBB", "x"?: n, "y"?: n, "w"?: n, "h"?: n, "opacity"?: 1..100}`
- `menu.placeLayers` — Place Layers (Library Layer Set / Replacement Layer) (Menu)  
  `{"menu": id, "graphics": [a menu graphic (as the project file holds it), ...] (bottom first), "x"?: n, "y"?: n (the top left of them all goes there; left out: where they were)} → {"graphics": [index, ...]}`
- `menu.setEffects` — Set Layer Effects (Object)  
  `{"menu": id, "graphic" | "text" | "button": index (an image or a shape / a text / a button's text), "effects": {"stroke"?: {"size", "color": [r, g, b], "opacity"}, "outerGlow"? / "innerGlow"?: {"size", "spread", "color", "opacity"}, "bevel"?: {"size", "angle", "highlight", "shadow"}, "overlay"?: {"color", "opacity"}} | null (none)}`
- `menu.setGraphic` — Change Graphic (Menu)  
  `{"menu": id, "index": n, "x"?: n, "y"?: n, "w"?: n, "h"?: n, "color"?: "#RRGGBB", "shape"?: string, "asset"?: id, "opacity"?: 1..100, "replacement"?: bool (Encore's replacement layer)}`
- `menu.moveGraphic` — Change Graphic Order (Menu)  
  `{"menu": id, "from": n, "to": n}`
- `menu.convertToButton` — Convert to Button (Menu); Ctrl+B (Mac: ⌘B)  
  `{"menu": id, "text"?: n, "graphic"?: n}`
- `menu.convertToObject` — Convert to Object (Menu)  
  `{"menu": id, "button": n}`
- `menu.removeGraphic` — Delete Graphic (Menu)  
  `{"menu": id, "index": n}`
- `menu.pasteObjects` — Paste (Edit)  
  `{"menu": id, "texts"?: [a text object (as the project file holds it)], "graphics"?: [a menu graphic (as the project file holds it)], "psdLayers"?: [{"menu": id, "layer": PSD layer id} (a layer of that menu's PSD, as the menu draws it on its canvas: a PNG of it is written into the folder of the project's menu files and placed as an image)], "dx"?: n, "dy"?: n (how far right and down of where they were, in frame pixels; all kept in the frame together), "from"?: id (the menu the texts, graphics and layers were copied from: on a DVD's menu of the other shape they are as wide on the screen, their places across from the left edge of the top one and their widths 3/4 onto 16:9, 4/3 onto 4:3), "fromWidescreen"?: bool (whether the menu they were copied on was 16:9 when they were copied, for the same: else 'from''s shape now; M6.1512: also for a menu gone since), "left"?: n (that left edge, in frame pixels: of a button pasted with them, which is over them; else the last text's, else the last graphic's, else that of the top layer in its PSD)} → {"texts": [index], "graphics": [index] (the graphics', then the layers' images), "left": n | null (the left edge they were widened about, on a menu of the other shape)}`
- `menu.pasteButtons` — Paste Buttons (Edit)  
  `{"menu": id, "buttons": [{"label": string, "rect": {"x": int, "y": int, "w": int, "h": int}, "target"?: Link, "autoActivate"?: bool, "button"?: Button (the whole button copied, as a project saves it; placed at rect)}]}`
- `menu.removeButtons` — Delete Buttons (Edit)  
  `{"menu": id, "buttons": [index]}`
- `menu.reorderButtons` — Reorder Button Numbers (Menu)  
  `{"menu": id, "order": [index]}`
- `menu.arrangeButtons` — Arrange (Object)  
  `{"menu": id, "buttons": [index], "arrange": "front" | "forward" | "backward" | "back"}`
- `menu.alignButtons` — Align (Object)  
  `{"menu": id, "buttons": [index], "align": "left" | "center" | "right" | "top" | "middle" | "bottom", "safeArea"?: bool}`
- `menu.distributeButtons` — Distribute (Object)  
  `{"menu": id, "buttons": [index], "axis": "horizontal" | "vertical", "safeArea"?: bool}`

## 25.12 Buttons (`button`)

- `button.setLabelOffset` — Set Button Text Position (Button)  
  `{"menu": id, "button": index, "x": int, "y": int} (the offset from where it was; outside the button, the button grows)`
- `button.setThumbnailOffset` — Set Button Video Thumbnail Position (Button)  
  `{"menu": id, "button": index, "x": int, "y": int} (the offset from where it was; outside the button, the button grows)`
- `button.setThumbnailArea` — Set Button Video Thumbnail Area (Button)  
  `{"menu": id, "button": index, "area": {"x": int, "y": int, "w": int, "h": int}} (frame coordinates, inside the button)`
- `button.setRect` — Set Button Position and Size (Button)  
  `{"menu": id, "button": index, "rect": {"x": int, "y": int, "w": int, "h": int}}`
- `button.setLink` — Set Link (Button)  
  `{"menu": id, "button": index, "target": Link}`
- `button.setStreams` — Set Button Audio / Subtitle (Button)  
  `{"menu": id, "button": index, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `button.setKind` — Set Button Kind (Button)  
  `{"menu": id, "button": index, "kind": "normal" | "chapter" | "next" | "previous" | "main"}`
- `button.setTextSubpicture` — Set Create Text Subpicture (Button)  
  `{"menu": id, "button": index, "on": bool}`
- `button.createSubpicture` — Create Subpicture (Button)  
  `{"menu": id, "buttons": [index, ...]}`
- `button.pasteSubpicture` — Paste as Subpicture (Edit); Shift+Ctrl+V (Mac: ⇧⌘V)  
  `{"menu": id, "button": index, "graphic"?: a menu graphic (as the project file holds it), "psdLayer"?: {"menu": id, "layer": PSD layer id} (one of the two: a layer of a menu's PSD, as the menu draws it)}`
- `button.setSubpicture` — Set Button Subpicture (Button)  
  `{"menu": id, "button": index, "path": "highlight.png" | null}`
- `button.setTransition` — Set Button Transition (Button)  
  `{"menu": id, "button": index, "asset": video asset id | null}`
- `button.setOverride` — Set Button Override (Button)  
  `{"menu": id, "button": index, "target": Link | null, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `button.setLabel` — Set Label (Button)  
  `{"menu": id, "button": index, "label": string}`
- `button.setRoutes` — Set Button Routes (Button)  
  `{"menu": id, "button": index, "up"?: n, "down"?: n, "left"?: n, "right"?: n}`
- `button.setName` — Set Button Name (Button)  
  `{"menu": id, "button": index, "name": string}`
- `button.setNameOptions` — Set Button Name Sync (Button)  
  `{"menu": id, "button": index, "syncName"?: bool, "nameFromLink"?: bool}`
- `button.setHighlightGroup` — Set Button Highlight Group (Button)  
  `{"menu": id, "button": index, "group": 1..2 (3 only on a menu that has a button in group 3, made before)}`
- `button.setAutoActivate` — Set Auto Activate (Button)  
  `{"menu": id, "button": index, "on": bool}`
- `button.setLabelFormat` — Set Button Text Format (Button)  
  `{"menu": id, "button": index, "fontStyle"?: string | null, "bold"?: bool, "italic"?: bool, "underline"?: bool, "strikethrough"?: bool, "caps"?: "normal" | "all" | "small", "align"?: "left" | "center" | "right" | "justify", "tracking"?: -1000..1000, "linePitch"?: 1..1000 | null (auto, 120 % of the size), "leading"?: -100..200, "kerning"?: true (metrics) | false | -1000..1000 (1/1000 em), "baseline"?: -100..100, "verticalScale"?: 1..1000, "horizontalScale"?: 1..1000, "script"?: "normal" | "superscript" | "subscript", "antialias"?: "none" | "crisp" | "strong" | "smooth" | "sharp", "tsume"?: 0..100, "mojikumi"?: "none" | "punctuationHalf" | "lineEndHalf" | "lineEndFull" | "punctuationFull", "kinsoku"?: "none" | "weak" | "strong", "kinsokuMethod"?: "pushInFirst" | "pushOutFirst" | "pushOutOnly", "hangingPunctuation"?: bool}`
- `button.setRects` — Move Buttons (Button)  
  `{"menu": id, "rects": [{"button": index, "rect": {"x": int, "y": int, "w": int, "h": int}}]}`

## 25.13 Menu color sets (`menucolorset`)

- `menucolorset.save` — New Menu Color Set (Menu)  
  `{"name": string, "colorSet": a colour set (as menu.replaceColorSet takes; 3 groups, a set from before, keep the third with it)}`
- `menucolorset.delete` — Delete Menu Color Set (Menu)  
  `{"name": string}`
- `menucolorset.export` — Export Menu Color Set (Menu); not undoable  
  `{"path": string, "colorSet": a colour set, "name"?: string (the set's name in an Encore file)} (an Encore colour set file, .cs; DiscCraft's own when the path ends in .dcmenucolors)`
- `menucolorset.read` — Read Menu Color Set (Menu); not undoable  
  `{"path": string} (an Encore colour set file, .cs, or DiscCraft's own, .dcmenucolors) -> {"colorSet": a colour set, "name": the file's name without its extension}`

## 25.14 The Library (`library`)

- `library.list` — Library Items (Library); not undoable  
  `{}`
- `library.newMenu` — New Menu from Library (Library)  
  `{"preset"?: string, "spec"?: MenuSpec, "name"?: string, "base"?: string, "labels"?: [string], "popup"?: bool}`
- `library.place` — Place Library Button (Library)  
  `{"menu": id, "preset"?: string, "button"?: ButtonSpec, "label"?: string, "x"?: n, "y"?: n (the button's centre, frame pixels: where it was dropped; left out: down then across from the title-safe corner, clear of the buttons)}`
- `library.chapterIndex` — Create Chapter Index (Menu)  
  `{"timeline": id, "name": string, "perPage"?: count, "labels"?: [string], "previous"?: string, "next"?: string}`
- `library.setBackground` — Set Library Background (Library)  
  `{"menu": id, "preset": string}`

## 25.15 First play and the title button (`nav`)

- `nav.setFirstPlay` — Set First Play (Navigation)  
  `{"target": Link}`
- `nav.setFirstPlayOverride` — Set Disc Override (Disc)  
  `{"target": Link | null, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `nav.setTitleRemote` — Set Title Button (Navigation)  
  `{"target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `nav.setMainTimeline` — Set Main Timeline (Disc)  
  `{"target": a timeline or a chapter playlist Link (its chapter or entry is dropped)}`

## 25.16 The Flowchart (`flowchart`)

- `flowchart.moveNode` — Move Flowchart Node (Flowchart)  
  `{"node": item id | 0 (the disc), "x": 0..100000, "y": 0..100000}`
- `flowchart.link` — Set Link (Flowchart)  
  `{"command": a link command's id, "params": its params, "node": the item it links to}`
- `flowchart.arrange` — Auto Layout (Flowchart)  
  `{"node"?: item id | 0 (the disc); without it, every node}`

## 25.17 The disc (`disc`)

- `disc.setName` — Set Disc Name (Disc)  
  `{"name": string}`
- `disc.setRomContent` — Set ROM Content Folder (Disc)  
  `{"path": string | null}`
- `disc.setLabel` — Set Disc Label (Disc)  
  `{"path": string | null}`
- `disc.setDescription` — Set Disc Description (Disc)  
  `{"description": string}`
- `disc.setUserOps` — Set Disc User Operations (Disc)  
  `{"prohibited": ["fastForward", ...]}`
- `disc.setAudio` — Set Disc Audio (Disc)  
  `{"track": 1..8 | null}`
- `disc.setAudioLanguage` — Set Disc Audio Language (Disc)  
  `{"language": "ja" | null}`
- `disc.setLayerBreak` — Set Layer Break (Disc)  
  `{"timeline": id, "time": ticks | "timecode": "00;45;12;15"} | {"timeline": null} (automatic)`
- `disc.setSubtitle` — Set Disc Subtitle (Disc)  
  `{"track": 1..32 | "off" | null}`
- `disc.setKind` — Set Disc Kind (Disc)  
  `{"kind": "dvd"|"bluRay" (a DVD made a Blu-ray takes Encore's Blu-ray video, 1080i59.94 or 1080i50 in H.264, when its own is SD with the automatic codec and it never was a Blu-ray; one it had stays), "video"?: as disc.setBlurayVideo's (with "bluRay": the Blu-ray video taken in place of that, as the Project Settings dialog gives it; the menus move once, onto its frame)}`
- `disc.setStandard` — Set TV Standard (Disc)  
  `{"standard": "ntsc"|"pal"}`
- `disc.setAspect` — Set Aspect Ratio (Disc)  
  `{"aspect": "4:3"|"16:9"}`
- `disc.setBlurayVideo` — Set Blu-ray Video (Disc)  
  `{"video": "sd"|"1080p23.976"|"1080p24"|"1080i59.94"|"1080i50"|"1440p23.976"|"1440p24"|"1440i59.94"|"1440i50"|"720p59.94"|"720p50"|"720p23.976"|"720p24"}`
- `disc.matchSourceFrameRate` — Same as Source Frame Rate (Disc)  
  `{"asset": id (a video asset)}`
- `disc.setBlurayCodec` — Set Blu-ray Codec (Disc)  
  `{"codec": "auto"|"h264"|"mpeg2"}`
- `disc.setBlurayRejectAudioTail` — Reject Blu-ray Audio Truncation (Disc)  
  `{"on": bool}`
- `disc.setBlurayRequireFlacLpcm` — Require LPCM for FLAC (Disc)  
  `{"on": bool}`
- `disc.setBluraySourceVideoOnly` — Keep Blu-ray Source Video Unless Transcode Is Selected (Disc)  
  `{"on": bool}`
- `disc.setCapacity` — Set Capacity (Disc)  
  `{"capacity": "dvd5"|"dvd9"|"bd25"|"bd50"|"bd100"|"bd128"|{"custom":{"bytes":n}}}`
- `disc.setParentalLevel` — Set Parental Level (Disc)  
  `{"level": 0..8}`
- `disc.setRegions` — Set Regions (Disc)  
  `{"regions": [1..8]}`
- `disc.setMenuOptions` — Change Menu Preferences (Edit ▸ Preferences)  
  `{"vertical"?: bool, "verticalWrap"?: bool, "verticalWrapMode"?: "same" | "next", "horizontal"?: bool, "horizontalWrap"?: bool, "horizontalWrapMode"?: "same" | "next", "excludeNextPrevious"?: bool, "syncButtonNames"?: bool, "nameButtonsFromLinks"?: bool}`
- `disc.usage` — Estimate Disc Usage (Disc); not undoable  
  `{}`
- `disc.forgetFit` — Use the Usual Bit Rate (Disc); not undoable  
  `{} → {"forgot": bool (false: the rates of the project as it is were not lowered)} (M6.1616: takes back the lower rates that a build again to fit, build.start's "fit", gave the project as it is, disc.usage's fittedBytes: the next estimate and build work out the usual rates, and the video is converted at them again)`

## 25.18 Blu-ray discs (`bluray`)

- `bluray.playlists` — Blu-ray Playlists (File ▸ Import); not undoable  
  `{"path": string (a drive, a disc folder, BDMV, .mpls)} → {"folder", "title", "main", "playlists": [{"playlist", "seconds", "chapters", "clips", "audio", "subtitles", "missing"?, "hevc"?, "error"?}]}`

## 25.19 FilmCraft (`filmcraft`)

- `filmcraft.sequences` — FilmCraft Project Sequences (Timeline); not undoable  
  `{"path": string (.fcproj)}`

## 25.20 The Project Preview (`preview`)

- `preview.open` — Open Preview (Preview); not undoable  
  `{"path"?: "a built disc: its VIDEO_TS folder, the folder holding BDMV (one that holds a VIDEO_TS too: the disc of the project's kind), a disc image (.iso) or a DDP image's folder, read in place (without it, from the project without building)", "menu"?: the VMGM's PGCN, "button"?: n (with menu, the button selected; from 1), "title"?: n, "chapter"?: n, "from"?: {"menu"|"timeline"|"slideshow"|"chapterPlaylist": id} (an item of the project, in place of menu and title, also one that is left off the disc; menu, title and from are refused for a built Blu-ray, which plays from its First Play), "parentalLevel"?: 1..8 (the player's parental level; a built Blu-ray reads it as an age in PSR13), "audioLanguage"?: "en" and so on (a built Blu-ray: the player's audio language), "subtitleLanguage"?: the same for subtitles, "country"?: "JP" and so on (the player's country, ISO 3166, which picks a DVD parental block's version; default US)}`
- `preview.key` — Remote Control Key (Preview); not undoable  
  `{"key": "up"|"down"|"left"|"right"|"enter"|"finish" (what plays has ended: a title, or one play of a menu)|"menu"|"title"|"next"|"previous"|"1" to "9" (the menu's button of that number, pressed)}`
- `preview.chapter` — Go to Chapter (Preview); not undoable  
  `{"chapter": n, "played"?: bool (the title has played on into it), "player"?: bool (the player goes there by itself, not the viewer: also where the disc prohibits it)}`
- `preview.streams` — Choose Audio and Subtitles (Preview); not undoable  
  `{"audio"?: 1..8, "subtitle"?: 1..32 | "off", "player"?: bool (the player's own choice, not the viewer's: also where the disc prohibits it)}`
- `preview.state` — Preview State (Preview); not undoable  
  `{"next"?: "end" | n (where the disc goes on by itself: the state when the title or the menu that plays has played to its end, or the title into its chapter n; the preview stays where it is) | ["end" | n, …] (16 at most: one after the other, the state after the last)} → {…, "prohibited": [names, as disc.setUserOps takes them] (what the disc prohibits where it is: those keys do nothing), "menuPlay": {"play": n (goes up with every play of a menu), "from": seconds (where in the menu the play starts: 0, or its loop point), "seconds": s | null (where it ends: "finish" is what comes then; null: the menu stays until a button is pressed)} | null (no menu, or a built disc)}`
- `preview.close` — Close Preview (Preview); not undoable  
  `{}`

## 25.21 Building (`build`)

- `build.start` — Build (File); not undoable  
  `{"output": "folder" | "iso" | "ddp" (DVD only), "path": string, "cache"?: string, "projectCache"?: bool (false: the transcodes of a saved project are kept beside the output, not beside the project), "audioLanguage"?: "ja", "fit"?: bool (true: a disc that comes out larger than the capacity is built again, at most twice, with lower rates for the video DiscCraft converts at a rate of its own, when they make it fit; the lower rates stay for the project as it is, see disc.usage's fittedBytes and disc.forgetFit)} → {"output": string, "titles": n, "chapters": n, "totalBytes": n, "seconds": n, "layerBreak": sector or null, "leftOff": [{"kind", "id", "name"}] (what is not on the disc, as nothing leads to it and it would stop the build), "otherDiscs": [string] (a folder's: the other kind's disc made before in the same folder, left as it is: a Blu-ray's BDMV and CERTIFICATE beside a DVD, a DVD's VIDEO_TS and AUDIO_TS beside a Blu-ray), "problems": [{"code", "message"}] (the errors of project.check the disc was built with all the same: a link that leads to nothing, say; ask project.check before a build to have them first; then what the build found making the titles' video that a player may not play right: timelineBitrateTooHigh, a clip DiscCraft converted at a bit rate of its own that a Blu-ray player may not have in time; and discTooLarge: the disc was made, but takes more bytes as it is written, its file system too, than the capacity the project has; and videoKeptOver: a clip's video came out over its bit rate and was not converted again to keep to it, as the cache's drive had no room for another copy of it, so the disc may be larger than estimated (its message says the bytes the drive needs free for that); a later build converts it again once the drive has the room), "fit": {"overBytes", "takenOffBytes", "bitrateBefore", "bitrateAfter"} or null (with discTooLarge: lower rates that would make it fit, what is taken off the room the titles have and the rate of the video DiscCraft converts at a rate of its own before and after, in bit/s; build again with "fit": true to have them; null for a disc that fits, and where lower rates would not make it fit: no video converted at a rate DiscCraft works out, the rates at their least; a DVD image or DDP image larger than a dual-layer DVD is not made: the build ends with an error that says its size, and "fit": true builds it again at lower rates as well when they make it fit), "fittedBytes": n (what the rates were lowered to take off the disc after a build that came out too large; 0: the usual rates), "rebuilt": n (with "fit": how many times the disc was built again at lower rates)}`
- `build.transcode` — Transcode Now (File ▸ Transcode); not undoable  
  `{"output": "folder" | "iso" | "ddp" (DVD only), "path": string, "cache"?: string, "projectCache"?: bool (as build.start's), "asset"?: id (only the timelines that use that asset; without it, the whole project)}`
- `build.revert` — Revert to Original (File ▸ Transcode); not undoable  
  `{"output": "folder" | "iso" | "ddp" (DVD only), "path": string, "cache"?: string, "projectCache"?: bool (as build.start's), "asset": id, or "assets": [id] (several at once, as Encore's of the assets chosen: the rates are worked out once)} → {"removed": the number of files removed}`
