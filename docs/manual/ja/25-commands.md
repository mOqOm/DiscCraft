# 25. コマンドの一覧

[目次](README.md) ・ 前の章: [24. 用語集](24-glossary.md#24-用語集) ・ 次の章: [26. 画面の項目の一覧](26-screen-reference.md#26-画面の項目の一覧)

> **この章でできること**
>
> - DiscCraft のすべてのコマンドと、そのパラメーターを調べる

DiscCraft のすべての操作はエンジンのコマンドで、画面からも、コマンドライン（`disccraft-cli exec` / `run`、[20 章](20-command-line.md#20-コマンドラインとスクリプト)）と MCP（[21 章](21-mcp.md#21-ai-エージェントから使うmcp)）からも同じことができる。この章は `disccraft-cli commands` が出す一覧と同じもので、DiscCraft のコマンドから作っている。

> **詳しく**
>
> - 各行は、コマンドの ID、名前（取り消しの履歴に出る名前）、パラメーター（JSON。英語のまま）
> - `"名前"?:` の `?` は省いてよいもの、`id` はプロジェクトの項目の番号（コマンドの結果や `project.inspect` で分かる）
> - 「取り消せない」と書いたコマンドは、取り消しの履歴に入らない（ファイルの書き出し、ビルド、プレビューなど）
> - `Link`（ボタン、終了時の動作、オーバーライドなどの行き先）は `"notSet"`（未設定）、`"stop"`、`"lastMenu"`、`"resume"` か、
>   `{"timeline": id, "chapter"?: index}`、`{"menu": id, "button"?: index}`、`{"playlist": id}`、
>   `{"chapterPlaylist": id, "entry"?: index}`、`{"slideshow": id}` のどれか 1 つ（`project.inspect` も同じ形で答える）
> - タイムラインの `"timecode"` は、いちばん前のビデオクリップが変換されるレートのフレームで数える（答えも画面も同じ:
>   [6.1](06-timelines.md#61-作成)）。NTSC の DVD のフィルムは 23.976（`00:00:04:12`）、HD の Blu-ray のタイトルはその形式のもの
>   （1080p23.976 は 1 秒 24 枚）、ほかはテレビ方式のもの（NTSC は 29.97 で `00;00;04;12`、PAL は 25）。ドロップフレームは 29.97
>   だけで、29.97 では `:` のあるタイムコードは番号を飛ばさずに数え、数字だけのもの（`100000`）は右から読む

## 25.1 プロジェクト (`file`)

- `file.new` — 新規プロジェクト（ファイル）。Ctrl+N（Mac は ⌘N）。取り消せない  
  `{"kind"?: "dvd"|"bluRay", "standard"?: "ntsc"|"pal", "discardChanges"?: bool (in the open window: lose its unsaved changes)}`
- `file.open` — プロジェクトを開く（ファイル）。Ctrl+O（Mac は ⌘O）。取り消せない  
  `{"path": string, "discardChanges"?: bool (in the open window: lose its unsaved changes)}`
- `file.save` — 保存（ファイル）。Ctrl+S（Mac は ⌘S）。取り消せない  
  `{"path"?: string, "moveCache"?: bool (false: the transcodes beside the old project file, or beside the output of a project not saved yet, stay there), "replace"?: bool (true: save over the project's file also when another program saved it after it was opened here)} → {"path", "leftBehind"?: [string] (files of the project that could not be put beside it and are still in the temporary folder)}`
- `file.saveAs` — 名前を付けて保存（ファイル）。Ctrl+Shift+S（Mac は ⇧⌘S）。取り消せない  
  `{"path": string, "moveCache"?: bool (false: the transcodes beside the old project file, or beside the output of a project not saved yet, stay there), "replace"?: bool (true: save over the project's file also when another program saved it after it was opened here)} → {"path", "leftBehind"?: [string] (files of the project that could not be put beside it and are still in the temporary folder)}`

## 25.2 プロジェクトパネルとチェック (`project`)

- `project.remove` — 項目を削除（プロジェクト）  
  `{"kind": "asset"|"timeline"|"menu"|"slideshow"|"playlist"|"chapterPlaylist", "id": id}`
- `project.duplicate` — 項目を複製（プロジェクト）  
  `{"kind": "timeline"|"menu"|"slideshow"|"playlist"|"chapterPlaylist", "id": id} → {"kind", "id"} (the copy)`
- `project.rename` — 名前を変更（プロジェクト）  
  `{"kind": "asset"|"timeline"|"menu"|"slideshow"|"playlist"|"chapterPlaylist", "id": id, "name": string}`
- `project.setDescription` — 説明を設定（プロジェクト）  
  `{"kind": "asset"|"timeline"|"menu"|"slideshow"|"chapterPlaylist", "id": id, "description": string}`
- `project.createFolder` — フォルダーを作成（プロジェクト）  
  `{"name"?: string, "parent"?: folder id}`
- `project.renameFolder` — フォルダーの名前を変更（プロジェクト）  
  `{"folder": id, "name": string}`
- `project.removeFolder` — フォルダーを削除（プロジェクト）  
  `{"folder": id, "withContents"?: bool (true: what is in it goes too, as in Encore; false, the default: it moves up)}`
- `project.moveToFolder` — フォルダーに移動（プロジェクト）  
  `{"id": item or folder id, "folder": folder id | null}`
- `project.check` — プロジェクトをチェック（プロジェクト）。取り消せない  
  `{}`
- `project.inspect` — プロジェクトを調べる（プロジェクト）。取り消せない  
  `{}`

## 25.3 取り消しとやり直し (`edit`)

- `edit.undo` — 取り消し（編集）。Ctrl+Z（Mac は ⌘Z）。取り消せない  
  `{"steps"?: 1..100}`
- `edit.redo` — やり直し（編集）。Ctrl+Shift+Z（Mac は ⇧⌘Z）。取り消せない  
  `{"steps"?: 1..100}`

## 25.4 アセット (`asset`)

- `asset.import` — アセットを読み込み（アセット）  
  `{"path": string} → {"asset": id, "programs"?: [{"name", "count"}] (a transport stream of several programs: the one with the largest picture is used)}`
- `asset.setPath` — アセットのファイルを置換（アセット）  
  `{"asset": id, "path": "file", "others": bool (also finds the project's other missing files, where they stood beside the old one)} → {"found"?: [asset] (with others), "shorter"?: [{"timeline", "clips", "sounds", "chapters", "empty"}] (video and sound clips that play less of the shorter file, black and silence where it ends; the chapters on that part; the clips with nothing left), "unused"?: [{"timeline", "clips", "sounds"}] (video and sound clips that keep their length in the longer file, or play again only up to the next clip)}`
- `asset.list` — アセットの一覧（アセット）。取り消せない  
  `{}`
- `asset.getMetadata` — アセットのメタデータ（アセット）。取り消せない  
  `{"asset": id}`
- `asset.setMetadata` — アセットのメタデータを書き込み（アセット）。取り消せない  
  `{"asset": id, "fields": {"dc:title"?: string, "dc:creator"?: "name; name", "xmp:Rating"?: "-1".."5", "xmpRights:Marked"?: "True" | "False", …: the properties the Metadata panel edits (prefix:name); an empty string removes one}}`
- `asset.compositions` — EffectCraft プロジェクトのコンポジション（アセット）。取り消せない  
  `{"asset": id}`
- `asset.setComposition` — アセットのコンポジションを選択（アセット）  
  `{"asset": id, "composition": string | null}`
- `asset.locateTranscoded` — トランスコードしたファイルを指定（ファイル ▸ トランスコードしたファイルを指定）  
  `{"asset": id, "disc": "dvd" | "bluray", "video": string | null (null: forget), "audio"?: string}`
- `asset.setTranscode` — トランスコード設定（アセット）  
  `{"asset": id, "kbps": number | null (null: automatic), "mode"?: "vbr" | "vbr2Pass" | "cbr" (VBR 1 pass / VBR 2 pass / CBR), "audio"?: "dolbyDigital" | "pcm" (the DVD's sound), "preset"?: string | null (the name of the DVD quality preset chosen), "film"?: bool (23.976 film shown by 3:2 pulldown, for an NTSC DVD; with its own rate only), "quality"?: 1-5 (how hard the encoder looks for movement: 5 for high quality, 2 for low; with its own rate only; left out: unchanged, 5 when automatic), "gopM"?: 2-8 | null (Encore's M Frames: up to M - 1 B pictures between reference pictures; null: 3), "gopN"?: 1-18 | null (Encore's N Frames: the frames of a GOP; made no longer than the DVD takes, 15 PAL, 14 film; null: DiscCraft's), "audioKbps"?: 64 | 80 | 96 | 112 | 128 | 160 | 192 | 224 | 256 | 320 | 384 | 448 | null (the rate of the Dolby Digital made of its sound; 5.1 at least 160; null: by its channels), "minKbps"?: 1000-40000 | null (Encore's Minimum Bitrate: the least rate VBR keeps to, no more than the target; a still that takes less at the finest quantiser stays under it; null: none), "fieldOrder"?: "progressive" | "upper" | "lower" | null (Encore's Field Order: None (Progressive), Upper, Lower; a source in the other order has its fields swapped and moved half a line, a progressive one stays progressive pictures; null: Automatic (based on source)) (the last five with its own rate only; left out: unchanged, null when automatic)}`
- `asset.setBlurayTranscode` — トランスコード設定 (Blu-ray)（アセット）  
  `{"asset": id, "kbps": number | null (null: automatic), "maxKbps"?: number (the peak; left out: kbps), "preset"?: string (the name of a quality preset), "video"?: "1080p23.976" | "1080p24" | "1080i59.94" | "1080i50" | "1440p23.976" | "1440p24" | "1440i59.94" | "1440i50" | "720p59.94" | "720p50" | "720p23.976" | "720p24" | null (the format of this video's title on an HD Blu-ray; null: the project settings, codec included; left out: unchanged), "codec"?: "h264" | "mpeg2" | null (the codec of this video's title on an HD Blu-ray; null: the project's; left out: unchanged), "quality"?: 1-5 (MPEG-2 quality; 3 for long-form presets; left out: 5), "mode"?: "vbr" | "vbr2Pass" | "cbr" (how the rate is kept; left out: vbr), "gopM"?: 2 | 3 | null (Encore's M Frames; the CPU's H.264 and MPEG-2 only; null: 3), "gopN"?: 1-60 | null (Encore's N Frames; made no longer than the Blu-ray takes: a second of its frame rate, two of H.264 whose peak is 15000 kbit/s or less; null: DiscCraft's), "audioKbps"?: 64 | 80 | 96 | 112 | 128 | 160 | 192 | 224 | 256 | 320 | 384 | 448 | 512 | 576 | 640 | null (the rate of the Dolby Digital made of its sound; 5.1 at least 160; null: by its channels), "minKbps"?: 1000-40000 | null (Encore's Minimum Bitrate, MPEG-2's only: the least rate VBR keeps to, no more than the target; null: none), "fieldOrder"?: "upper" | "lower" | null (Encore's Field Order of an interlaced format; a source in the other order has its fields swapped and moved half a line; a progressive format stays progressive; null: Automatic (based on source)) (the last five with its own rate only; left out: none)}`
- `asset.fitsBluray` — Blu-ray の形式にそのまま合うか（アセット）。取り消せない  
  `{"asset": id, "video": "sd" | "1080p23.976" | "1080p24" | "1080i59.94" | "1080i50" | "1440p23.976" | "1440p24" | "1440i59.94" | "1440i50" | "720p59.94" | "720p50" | "720p23.976" | "720p24"} → {"fits": bool (whether this video goes into a title of that format without transcoding)}`
- `asset.setRendering` — レンダリングの設定 (最高レンダリング画質、フレームブレンド)（アセット）  
  `{"asset": id, "maxRenderQuality"?: bool (Use Maximum Render Quality: scaling with a Lanczos filter, stretched by the scale when scaling down), "frameBlend"?: bool (Use Frame Blending: a picture that falls between two frames of the source mixes them by nearness)} (what is left out stays as it is)`
- `asset.setIgnoreAlpha` — 素材を解釈 (アルファチャンネルを無視)（アセット）  
  `{"asset": id, "ignore": bool}`
- `asset.setPixelAspect` — 素材を解釈（アセット）  
  `{"asset": id, "aspect": [width, height] | null (null: the file's pixel aspect ratio)}`
- `asset.pixelAspect` — ピクセル縦横比（アセット）。取り消せない  
  `{"asset": id}`
- `asset.pending` — 読み込み中のアセットを確認（アセット）。取り消せない  
  `{}`
- `asset.probe` — アセットの長さを調べる（アセット）。取り消せない  
  `{"asset": id, "wait": bool (default true; false: when not open yet, opens it in the background and returns {"pending": true})}`
- `asset.thumbnail` — アセットのサムネイルを作成（アセット）。取り消せない  
  `{"asset": id, "edge"?: 16..=1920 (the longer side at most; default 128)}`
- `asset.saveFrame` — フレームをファイルとして保存（アセット）。取り消せない  
  `{"asset": id, "seconds": f64, "path": "….png"}`
- `asset.frame` — アセットのフレームを取り出す（アセット）。取り消せない  
  `{"asset": id (a video, or a picture: placed on the disc's frame as a still clip shows it), "seconds": f64, "bright"?: bool, "poster"?: bool, "bars"?: bool, "title"?: "4:3" | "16:9" (on a DVD: the whole frame of a title of that shape, as a video thumbnail shows it), "width"?: n, "height"?: n (the frame to fit it in, with bands), "wait"?: bool (default true; false: when not open yet, opens it in the background and returns {"pending": true})}`
- `asset.transcodeStatus` — アセットのトランスコードの状態（アセット）。取り消せない  
  `{"output"?: "folder" | "iso" | "ddp", "path"?: string, "projectCache"?: bool (as build.start's)} → {"assets": [{"asset": id, "status", "madeAgain": bool ("untranscoded" only as the build takes away the HD video that cache has of it, over its bit rate, and encodes it again in its place: a build's room counts none of it), "otherKind": bool (transcoded for the other kind of disc: in the saved project's cache for it, or located), "fits", "fitsDvd", "fitsBluray", "dvdReason", "soundReason": {"code": "dolbyDigitalChanges", "message", "timecode", "from", "to": {"channels": "2.0" | "5.1" | "1+1"…, "kbps", "sampleRate"}} | null (why its Dolby Digital is converted rather than going on as it is: it changes its form where a title plays it, first at that time of the file)}], "takenOutBytes": n (what that build makes in its cache and is not there yet, but for the titles a Blu-ray encodes itself: what it takes out of the videos that go on a DVD as they are, the videos it converts for a DVD (each whole and once) and joins for its titles, the sound it converts, joins, cuts, moves and takes out of its files, and the moving menus; 0 without "path")}`

## 25.5 タイムライン (`timeline`)

- `timeline.import` — タイムラインとして読み込み（ファイル ▸ 読み込み）  
  `{"paths": [string] (videos, or sounds: a sound's timeline has no video and the sound on audio track 1, and plays black, or pictures: a picture's timeline has one still clip), "stillSeconds"?: number (a picture's still clip, 6 when left out)} → {"assets": [id], "timelines": [id], "soundLeftOut"?, "soundAsItIs"?, "soundStreamsLeftOut"?, "subtitlesLeftOut"? (as timeline.create gives), "programs"? (as asset.import gives)}`
- `timeline.create` — タイムラインを作成（タイムライン）  
  `{"asset"?: id (left out: an empty timeline; a sound: no video and the sound on audio track 1, which plays black; a picture: one still clip), "name"?: string, "stillSeconds"?: number (a picture's still clip, 6 when left out)} → {"timeline", "soundLeftOut"?: [string] (sound of the video that no disc takes and DiscCraft cannot decode, such as Dolby TrueHD: it has no track), "soundAsItIs"?: [string] (DTS: its track goes on the disc as it is and is not heard before), "soundStreamsLeftOut"?: [number] (the video's sound streams past the 8 audio tracks a timeline has, 0 = its first: they get no track), "subtitlesLeftOut"?: [{"format", "language", "why"}] (subtitle tracks of the video that the timeline did not get: "format" for one that is not read, such as WebVTT in an MP4, "nothing" for an empty or damaged one, "full" past 32), "unreadCharacters"?: number (characters of its subtitles that have no text, such as those a Japanese broadcaster sends as drawings: each is written as 〓)}`
- `timeline.addChapter` — チャプターを追加（タイムライン）。C  
  `{"timeline": id, "timecode"?: "HH:MM:SS;FF", "time"?: ticks, "name"?: string, "apart"?: bool (true: 0.4 seconds or more from the other chapters, as Encore adds one: on a GOP, the next one when that is nearer; elsewhere, 0.4 seconds after the chapter before or before the one after, when nearer than that; none where that too is nearer)}`
- `timeline.appendVideo` — ビデオクリップを追加（タイムライン）  
  `{"timeline": id, "asset": id (a video, or a picture: a still clip), "stillSeconds"?: number (a still clip's length, 6 when left out)} → {"clip", "chapter", "audioTrack": number or null, "time", "timecode", "soundLeftOut"?, "soundAsItIs"?, "soundStreamsLeftOut"?, "subtitlesLeftOut"? (as timeline.create gives), "soundNotJoined"?: true (its sound or that of the clips before is DTS, and the other is not)}`
- `timeline.removeVideo` — ビデオクリップを削除（タイムライン）  
  `{"timeline": id, "clip": index (1 = the second clip), "ripple"?: bool (false: its place is left empty)}`
- `timeline.trimVideo` — ビデオクリップをトリム（タイムライン）  
  `{"timeline": id, "clip": index (0 on a timeline of sound alone, for the black kept at its end), "edge": "in" | "out", "timecode"?: "HH:MM:SS;FF", "time"?: ticks} → {"start", "end": frames of the file or null (to its end), "endGap"?: frames (the out edge of the last clip with black kept after it, a shorter file having been put in its place: the end of that black, which a time before the clip's own end takes off)}`
- `timeline.moveVideo` — ビデオクリップを移動（タイムライン）  
  `{"timeline": id, "clip": index, "timecode"?: "HH:MM:SS;FF", "time"?: ticks}`
- `timeline.clips` — ビデオクリップの一覧。取り消せない  
  `{"timeline": id} → {"clips": [{"asset", "start", "duration", "sourceStart", "still"?: true (a still clip: a picture), "scale"?: "scaleAndMatte" | "scaleAndCrop" | "noScale"}], "duration" (the timeline's: its clips, or to the end of its sound when that goes on past them, which plays over black), "endGap"?: frames (the black the timeline keeps after its last clip, a shorter file having been put in its place)}`
- `timeline.stepGop` — GOP へ移動。取り消せない  
  `{"timeline": id, "timecode"?: "HH:MM:SS;FF", "time"?: ticks, "forward"?: bool (false: the previous GOP)} → {"time": ticks or null (no GOP to go to: forward from the last GOP, back from the start, in a clip whose GOPs are not known (H.264, a file converted from another rate), in the empty stretch in front of a clip, past the end of the video; the Monitor's playhead stays)}`
- `timeline.removeChapter` — チャプターを削除（タイムライン）  
  `{"timeline": id, "chapter": index}`
- `timeline.moveChapter` — チャプターを移動（タイムライン）  
  `{"timeline": id, "chapter": index, "timecode"?: "HH:MM:SS;FF", "time"?: ticks}`
- `timeline.renameChapter` — チャプターの名前を変更（タイムライン）  
  `{"timeline": id, "chapter": index, "name": string}`
- `timeline.setPosterFrame` — ポスターフレームを設定（タイムライン）  
  `{"timeline": id, "chapter": index, "time"?: ticks | null, "timecode"?: string}`
- `timeline.setChapterEndAction` — チャプターの終了時の動作を設定（タイムライン）  
  `{"timeline": id, "chapter": index, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `timeline.setChapterOverride` — チャプターの上書きを設定（タイムライン）  
  `{"timeline": id, "chapter": index, "target": Link | null, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `timeline.setEndAction` — 終了時の動作を設定（タイムライン）  
  `{"timeline": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `timeline.setParentalLevel` — ペアレンタルレベルを設定（タイムライン）  
  `{"timeline": id, "level": null (the disc's level) | 0 (none) | 1-8}`
- `timeline.setParentalAlternative` — 許可されないときの再生を設定（タイムライン）  
  `{"timeline": id, "target": Link (not set: stop)}`
- `timeline.setParentalChapter` — チャプターのペアレンタルの代替を設定（タイムライン）  
  `{"timeline": id, "chapter": from 0 (the chapter's number - 1), "level": 2-8 (players below this level play the alternative) | null (no alternative), "asset"?: id (the alternative video; needed with level)}`
- `timeline.setMenuRemote` — リモコンメニューを設定（タイムライン）  
  `{"timeline": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `timeline.setPopupMenu` — ポップアップメニューを設定（タイムライン）  
  `{"timeline": id, "menu": id | null}`
- `timeline.list` — タイムラインの一覧（タイムライン）。取り消せない  
  `{}`
- `timeline.addAudioTrack` — オーディオトラックを追加（タイムライン）  
  `{"timeline": id, "asset": id, "language"?: string, "stream"?: number (the file's sound stream, 0 = its first)}`
- `timeline.addSubtitleTrack` — 字幕トラックを追加（タイムライン）  
  `{"timeline": id, "asset": id (.srt), "language"?: string (without it, the one at the end of the file's name, as in movie.en.srt or movie.jpn.srt; a VobSub's own), "stream"?: number (a VobSub's language, 0 = the file's first; without it every language of the file becomes a track), "justify"?: "left" | "center" | "right", "frame"?: [left, top, right, bottom] (0 to 10000), "align"?: 0-100 (from the top) | null (the bottom) (the side, the text frame and the place of the file's text subtitles that have no place of their own, kept in the project as the track's own; the import dialog gives Encore's, left, [1000, 1000, 9000, 9000] and the bottom)} → {"track", "tracks"}`
- `timeline.duplicateSubtitleTrack` — トラックを複製（編集）  
  `{"timeline": id, "track": index} → {"track"} (a copy of the subtitle track, its file, language, colour group and clips, after the last one)`
- `timeline.importSourceChapters` — ソースのチャプターをチャプターポイントに（タイムライン）  
  `{"timeline": id, "replace"?: bool (replaces the chapter points there are)} → {"added", "skipped"} (the chapters in an mkv or mp4)`
- `timeline.importSourceSubtitles` — ビデオ内の字幕を字幕トラックに（タイムライン）  
  `{"timeline": id} → {"added", "extended", "there", "skipped", "subtitlesLeftOut"?, "unreadCharacters"? (as timeline.create gives)} (the subtitles in the files of all the clips: an mkv's, an mp4 / mov's text and VobSub tracks, a television recording's DVB subtitles, teletext and ARIB captions, and a Blu-ray clip's PGS, are taken out to .srt / .sup / .idx in '<project>.subtitles' and added as subtitle tracks, one for each language; a track that has some of them from before is extended, and one that has them all is left as it is (there); a DVD draws PGS in its four colours, a Blu-ray makes VobSub PGS)`
- `timeline.importFilmCraftMarkers` — FilmCraft のマーカーをチャプターに（タイムライン）  
  `{"timeline": id, "path": string (.fcproj), "sequence"?: string, "all"?: bool}`
- `timeline.setSubtitleColors` — タイムラインのカラーセットを設定（タイムライン）  
  `{"timeline": id, "groups": [{"fill": [r, g, b], "fillOpacity"?: 0-100, "stroke": [r, g, b], "strokeOpacity"?: 0-100, "antialias"?: [r, g, b], "antialiasOpacity"?: 0-100} x 3] | null (the project's Timeline Default), "timelineDefault"?: bool (the groups become the project's Timeline Default, which every timeline and slideshow without a set of its own shows, and this one goes on it)}`
- `timeline.setSubtitleGroup` — 字幕トラックのカラーグループを設定（タイムライン）  
  `{"timeline": id, "track": index, "group": 1-3}`
- `timeline.removeSubtitleTrack` — 字幕トラックを削除（タイムライン）  
  `{"timeline": id, "track": index}`
- `timeline.setAspect` — タイムラインの縦横比を設定（タイムライン）  
  `{"timeline": id, "aspect": "4:3" | "16:9" | null (the disc's)}`
- `timeline.setOverride` — 上書きを設定（タイムライン）  
  `{"timeline": id, "target": Link | null, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `timeline.setUserOps` — ユーザー操作を設定（タイムライン）  
  `{"timeline": id, "prohibited": ["fastForward", ...]}`
- `timeline.trimAudio` — オーディオクリップをトリム（タイムライン）  
  `{"timeline": id, "track": index, "clip"?: number (0 = the first clip), "edge": "in" | "out", "timecode"?: "HH:MM:SS;FF", "time"?: ticks} → {"start", "trimStart", "trimEnd": frames of the file or null (to its end), "endGap"?: frames (the black the clip keeps after its sound, a shorter file having been put in its place: the out edge is the end of that black, which a time in it or past it leaves as it is, and a time in the sound takes off)}`
- `timeline.moveAudio` — オーディオクリップを移動（タイムライン）  
  `{"timeline": id, "track": index, "clip"?: number (0 = the first clip), "timecode"?: "HH:MM:SS;FF", "time"?: ticks}`
- `timeline.setAudioStream` — オーディオトラックのストリームを設定（タイムライン）  
  `{"timeline": id, "track": index, "stream": number (the file's sound stream, 0 = its first)}`
- `timeline.setTrackLanguage` — トラックの言語を設定（タイムライン）  
  `{"timeline": id, "kind": "audio"|"subtitle", "track": index, "language": "ja" (ISO 639-1, or "")}`
- `timeline.addAudioClip` — オーディオクリップを追加（タイムライン）  
  `{"timeline": id, "track": index, "asset": id, "timecode"?: "HH:MM:SS;FF", "time"?: ticks (left out: after the last clip)}`
- `timeline.removeAudioClip` — オーディオクリップを削除（タイムライン）  
  `{"timeline": id, "track": index, "clip": number (0 = the first clip)}`
- `timeline.removeAudioTrack` — オーディオトラックを削除（タイムライン）  
  `{"timeline": id, "track": index}`
- `timeline.setStillScale` — 静止画のクリップの拡大・縮小を設定  
  `{"timeline": id, "clip": index (a still clip), "scale": "scaleAndMatte" | "scaleAndCrop" | "noScale"}`
- `timeline.importBluray` — Blu-ray から読み込み（ファイル ▸ 読み込み）  
  `{"path": string, "playlist"?: number (default: the longest), "name"?: string, "subtitlesLater"?: bool (true: the subtitles, the DTS sound and the Dolby Digital of Dolby TrueHD sound are not taken out but returned as subtitleJobs)} → {"timeline", "playlist", "clips", "chapters", "audioTracks", "audioLeftOut": [string], "subtitleTracks", "subtitlesLeftOut": [string], "subtitleJobs": [job], "assets": [id], "existing": bool (a timeline of the same clips was there already)}`
- `timeline.addBluraySubtitle` — Blu-ray の字幕を字幕トラックに（タイムライン）  
  `{"job": job (one of subtitleJobs, after it is taken out)} → {"asset", "track", "kind": "subtitle" | "audio"}`
- `timeline.clearClips` — タイムラインのオブジェクトをクリア（編集）  
  `{"timeline": id, "clips": [clip] (each {"kind": "video", "clip": number} (0 the first video clip), {"kind": "audio", "track": number, "clip": number} (as timeline.removeAudioClip numbers it) or {"kind": "subtitle", "track": number, "cue": number} (as subtitle.removeCue numbers it on that track), and chapter points chosen with them, {"kind": "chapter", "chapter": number} (0 the first))} → {}. Each clip goes as Edit ▸ Clear takes one: a video clip leaves its place empty (the last one too: the video track is left empty), an audio track whose every clip goes stays, empty; each chapter point goes but the first, which stays (Encore)`
- `timeline.rippleDeleteClips` — リップル削除（編集）  
  `{"timeline": id, "clips": [clip] (as timeline.clearClips)} → {}. Each track closes up on its own: the clips after a removed one on its track move up by its length (a video clip as timeline.removeVideo with "ripple" moves the rest, the subtitles of a subtitle clip's track, the clips of an audio clip's track); each chapter point among them goes but the first, and the others stay where they are (Encore)`
- `timeline.moveClips` — クリップを移動（タイムライン）  
  `{"timeline": id, "clips": [clip] (as timeline.clearClips; the chapter points among them alone are moved too), "by": ticks (later when more than 0, by whole frames)} → {"by": ticks (as far as they all went: they stay together, and stop before the timeline's start and at a clip that is not moved)}. A chapter point among them that a moved video clip does not take along goes as far, to the GOP start at or before it as timeline.moveChapter puts it; the first stays at the start (Encore)`
- `timeline.trimClips` — クリップをトリム（タイムライン）  
  `{"timeline": id, "clips": [clip] (as timeline.clearClips; a chapter point among them is left), "edge": "in" | "out", "by": ticks (later when more than 0, by whole frames)} → {}. That edge of each clip goes that far, or as far as its own trim lets it (a video clip's to a GOP start, as timeline.trimVideo)`

## 25.6 字幕 (`subtitle`)

- `subtitle.cues` — 字幕の一覧（タイムライン）。取り消せない  
  `{"asset": id, "timeline"?: id, "track"?: index (the times on that timeline, whose clips may have been trimmed or moved; left out: the file's own)} → {"cues": [{"cue", "start", "end", "text", …}], "edited", "pictures"?: true (a disc's subtitle pictures, a .sup or a VobSub's .idx: each picture's number and times, with no text)}`
- `subtitle.addCue` — 字幕を追加（タイムライン）  
  `{"asset": id, "start": ticks, "end"?: ticks, "text"?: string, "group"?: 1-3, "stroke"?: "none" | "thin" | "medium" | "thick" | "extraThick", "align"?: 0-100, "justify"?: "left" | "center" | "right" | null (left out: left, as Encore adds one; null: center), "frame"?: [left, top, right, bottom] (the text frame in hundredths of a percent of the picture, 0-10000, at least 200 wide and high) | null (left out: the title-safe area [1000, 1000, 9000, 9000], as Encore adds one; null: the subtitle area of subtitle files), "image"?: {"path", "area", "colors"} (a picture subtitle's, as subtitle.cues lists it), "timeline"?: id, "track"?: index (the times are those on that timeline; left out: the file's own; a track whose file another track shows too gets a copy of its own first, the answer's "asset")}`
- `subtitle.setCue` — 字幕を変更（タイムライン）  
  `{"asset": id, "cue": index, "start"?: ticks, "end"?: ticks, "text"?: string, "group"?: 1-3 | null, "stroke"?: "none" | "thin" | "medium" | "thick" | "extraThick" | null, "align"?: 0-100 | null, "justify"?: "left" | "center" | "right" | null, "frame"?: [left, top, right, bottom] (the text frame in hundredths of a percent of the picture, 0-10000, at least 200 wide and high) | null (null: the subtitle area of subtitle files), "timeline"?: id, "track"?: index (the times are those on that timeline; left out: the file's own; a track whose file another track shows too gets a copy of its own first, the answer's "asset")}`
- `subtitle.placeCues` — 字幕の時間を変更（タイムライン）  
  `{"asset": id, "timeline": id, "track": index, "cues": [{"cue": index, "start": ticks, "end": ticks}] (subtitles as subtitle.cues numbers them, and where each is to be on the timeline)} → {"cues": [index] (each one's number afterwards, in the order given), "asset"}; or of several tracks of the timeline at once: {"timeline": id, "tracks": [{"asset": id, "track": index, "cues": [...]}]} → {"tracks": [{"cues": [index], "asset"}]} (in the order given; all of them or none, one undo step). They go there all at once, past other subtitles too, as Encore's Subtitle Clip sheet puts them (its Duration, In-Point and Out-Point); refused when one would start before zero, end before it starts, or overlap another subtitle where they all are then (a track whose file another track shows too gets a copy of its own first, the answer's "asset")`
- `subtitle.removeCue` — 字幕を削除（タイムライン）  
  `{"asset": id, "cue": index, "ripple"?: bool (Ripple Delete: the subtitles the track shows after it move up by its length on the timeline; needs "timeline" and "track"), "timeline"?: id, "track"?: index (a track whose file another track shows too gets a copy of its own first, the answer's "asset"; left out: the file's subtitles on every track)}`
- `subtitle.importToTrack` — 字幕をトラックに読み込み（タイムライン）  
  `{"timeline": id, "track": index, "asset": id (the subtitle file read, as asset.import gives it), "justify"?: "left" | "center" | "right", "frame"?: [left, top, right, bottom] (0 to 10000), "align"?: 0-100 (from the top) | null (the bottom) (the place of the file's text subtitles that have none of their own, as timeline.addSubtitleTrack gives it)} → {"added", "removed", "asset"} (the file's subtitles go on the track at their times on the timeline, as Encore imports into a track that is there: each subtitle of the track that overlaps one of them goes, the others stay; a track whose file another track shows too gets a copy of its own first, the answer's "asset")`
- `subtitle.readImageScript` — 画像スクリプトを読む（タイムライン）。取り消せない  
  `{"path": string, "fab"?: bool (a FAB image script), "folder"?: string (a FAB script's pictures; default: the script's folder)}`
- `subtitle.importImageScript` — 字幕を読み込み (画像スクリプト)（タイムライン）  
  `{"path": string, "fab"?: bool, "folder"?: string, "background"?: "#rrggbb", "fill"?: "#rrggbb", "outline"?: "#rrggbb" (default: #ffffff, #ff0000 and #000000, the colors Encore's Map Colors starts with), "offset"?: ticks (Relative: added to every timecode), "skip"?: bool (Encore's Skip All: a subtitle whose picture is not found, or that starts before the one before it ends, is left out; without it the script is refused)}`
- `subtitle.exportSrt` — 字幕を書き出し（タイムライン）。取り消せない  
  `{"asset": id, "path": string (.txt: Encore's text script, otherwise SRT), "timeline"?: id, "track"?: index (the subtitles as that timeline shows them; left out: as the file has them)}`
- `subtitle.fixGaps` — ギャップを修正（タイムライン）  
  `{"timeline": id, "track": index} → {"fixed": number (gaps of the track made five frames or more), "left": number (gaps still less: a clip beside them would be shorter than 12 frames), "asset": id (the subtitles changed: a track whose file another track shows too gets a copy of its own first)}. Each gap under five frames: the earlier clip ends half the frames it lacks sooner (rounded down), the later one starts the rest later, each only if it stays 12 frames or longer. Only a Blu-ray title whose frame is not 720x480 (HD, PAL) needs the gaps`

## 25.7 字幕のカラーセット (`colorset`)

- `colorset.save` — 字幕のカラーセットに名前を付けて保存（タイムライン）  
  `{"name": string, "timeline"?: id, "slideshow"?: id} (the colours kept as a named set of the project, which the timeline or slideshow goes on)`
- `colorset.apply` — 字幕のカラーセットを適用（タイムライン）  
  `{"name": string, "timeline"?: id, "slideshow"?: id} (the timeline or slideshow goes on the project's named set, which every timeline and slideshow on it shares)`
- `colorset.delete` — 字幕のカラーセットを削除（タイムライン）  
  `{"name": string} (the timelines and slideshows on it go to the Timeline Default)`
- `colorset.export` — 字幕のカラーセットを書き出し（タイムライン）。取り消せない  
  `{"timeline"?: id, "slideshow"?: id, "path": string, "name"?: string (the set's name in an Encore file)} (an Encore colour set file, .cs; DiscCraft's own when the path ends in .dccolors)`
- `colorset.import` — 字幕のカラーセットを読み込み（タイムライン）  
  `{"timeline"?: id, "slideshow"?: id, "path": string, "reserved"?: [string]} (an Encore colour set file, .cs, or DiscCraft's own, .dccolors; "reserved": names no set is kept under, taken as a set's are: the window's name of the Timeline Default; the set is kept under the file's name without its extension when that is free, and the timeline or slideshow goes on it; else it takes the colours as its own) -> {"name": that name, "saved": bool, "taken": bool (a set has that name already)}`

## 25.8 スライドショー (`slideshow`)

- `slideshow.import` — スライドショーとして読み込み（ファイル ▸ 読み込み）  
  `{"paths": [string]}`
- `slideshow.create` — スライドショーを作成（スライドショー）  
  `{"name"?: string, "slideSeconds"?: number, "assets"?: [id] (what the Project panel has chosen, as Encore's New ▸ Slideshow: the pictures become the slides and the sounds the audio, each in the order of their names, other kinds are left out, and the show is named after the first picture, else the first sound)}`
- `slideshow.addSlide` — スライドを追加（スライドショー）  
  `{"slideshow": id, "asset": id, "seconds"?: number}`
- `slideshow.addSlides` — スライドを追加 (複数)（スライドショー）  
  `{"slideshow": id, "assets": [id] (pictures, added in this order), "before"?: index (the gap they go to: before the slide at it; without it, the end), "seconds"?: number}`
- `slideshow.setSlideDuration` — スライドの長さを設定（スライドショー）  
  `{"slideshow": id, "slide": index, "seconds"?: number, "timecode"?: string, "time"?: ticks}`
- `slideshow.setSlideScale` — スライドの拡大・縮小を設定（スライドショー）  
  `{"slideshow": id, "slide": index, "scale": "scaleAndMatte" | "scaleAndCrop" | "noScale"}`
- `slideshow.setSlideSubtitle` — スライドの字幕を作成（スライドショー）  
  `{"slideshow": id, "slide": index, "on"?: bool, "name"?: bool, "description"?: bool, "stroke"?: "none" | "thin" | "medium" | "thick" | "extraThick", "align"?: 0-100, "group"?: 1-3}`
- `slideshow.setSlideText` — スライドの名前と説明を設定（スライドショー）  
  `{"slideshow": id, "slide": index, "name"?: string, "description"?: string}`
- `slideshow.setSlideTransition` — スライドのトランジションを設定（スライドショー）  
  `{"slideshow": id, "slide": index, "kind": "none" | "crossDissolve" | "dipToBlack" | "wipe" | "gradientWipe" | "clockWipe" | "zoom" | "push" | "slide" | "pageTurn" | "crossStretch" | "stretch" | "stretchIn" | "stretchOut" | "stretchOver" | "cubeSpin" | "tumbleAway" | "irisRound" | null, "seconds"?: number, "timecode"?: string, "time"?: ticks, "direction"?: "westToEast" | "eastToWest" | "northToSouth" | "southToNorth" | "northwestToSoutheast" | "northeastToSouthwest" | "southeastToNorthwest" | "southwestToNortheast", "reverse"?: bool, "borderWidth"?: 0-1000 (pixels), "borderColor"?: [r, g, b], "antiAliasing"?: "off" | "low" | "medium" | "high", "position"?: [x, y] (0-10000 pixels of the frame; Zoom's and Iris Round's centre)}`
- `slideshow.setTransition` — スライドショーのトランジションを設定（スライドショー）  
  `{"slideshow": id, "kind"?: "none" | "crossDissolve" | "dipToBlack" | "wipe" | "gradientWipe" | "clockWipe" | "zoom" | "push" | "slide" | "pageTurn" | "crossStretch" | "stretch" | "stretchIn" | "stretchOut" | "stretchOver" | "cubeSpin" | "tumbleAway" | "irisRound", "seconds"?: number, "timecode"?: string, "time"?: ticks, "direction"?: "westToEast" | "eastToWest" | "northToSouth" | "southToNorth" | "northwestToSoutheast" | "northeastToSouthwest" | "southeastToNorthwest" | "southwestToNortheast", "reverse"?: bool, "borderWidth"?: 0-1000 (pixels), "borderColor"?: [r, g, b], "antiAliasing"?: "off" | "low" | "medium" | "high", "position"?: [x, y] (0-10000 pixels of the frame; Zoom's and Iris Round's centre)}`
- `slideshow.setSubtitleColors` — スライドショーの字幕のカラーセットを設定（スライドショー）  
  `{"slideshow": id, "groups": [{"fill": [r, g, b], "fillOpacity"?: 0-100, "stroke": [r, g, b], "strokeOpacity"?: 0-100, "antialias"?: [r, g, b], "antialiasOpacity"?: 0-100} x 3] | null (the project's Timeline Default), "timelineDefault"?: bool (the groups become the project's Timeline Default, which every timeline and slideshow without a set of its own shows, and this one goes on it)}`
- `slideshow.setSlideEffect` — スライドのパンとズームを設定（スライドショー）  
  `{"slideshow": id, "slide": index, "on"?: bool, "pan"?: "none" | "left" | "right" | "up" | "down" | "northwestToSoutheast" | "northeastToSouthwest" | "southeastToNorthwest" | "southwestToNortheast" | "northToCenter" | "eastToCenter" | "southToCenter" | "westToCenter" | "northwestToCenter" | "northeastToCenter" | "southeastToCenter" | "southwestToCenter", "zoom"?: "in" | "out" | "none"}`
- `slideshow.pasteAttributes` — スライドの設定を貼り付け（スライドショー）  
  `{"slideshow": id, "slides": [index], "transition": {"kind": "none" | "crossDissolve" | "dipToBlack" | "wipe" | "gradientWipe" | "clockWipe" | "zoom" | "push" | "slide" | "pageTurn" | "crossStretch" | "stretch" | "stretchIn" | "stretchOut" | "stretchOver" | "cubeSpin" | "tumbleAway" | "irisRound", "seconds"?: number, "timecode"?: string, "time"?: ticks} | null (null: the slideshow's), "transitionOptions"?: {"direction"?, "reverse"?, "borderWidth"?, "borderColor"?, "antiAliasing"?, "position"?} (as setSlideTransition's; left out, or each one left out: the first), "panZoom": bool, "pan"?: "none" | "left" | "right" | "up" | "down" | "northwestToSoutheast" | "northeastToSouthwest" | "southeastToNorthwest" | "southwestToNortheast" | "northToCenter" | "eastToCenter" | "southToCenter" | "westToCenter" | "northwestToCenter" | "northeastToCenter" | "southeastToCenter" | "southwestToCenter", "zoom"?: "in" | "out" | "none"}`
- `slideshow.setRandomPanZoom` — スライドショーのランダムなパンとズームを設定（スライドショー）  
  `{"slideshow": id, "on": bool, "seed"?: number (the same seed, the same picks; without it, new ones each time)}`
- `slideshow.setManualAdvance` — スライドショーの手動で進めるを設定（スライドショー）  
  `{"slideshow": id, "manual": bool, "slide"?: index (that slide only; without it, the whole slideshow)}`
- `slideshow.setDefaultDuration` — スライドショーのスライドの長さを設定（スライドショー）  
  `{"slideshow": id, "seconds"?: number, "timecode"?: string, "time"?: ticks}`
- `slideshow.removeSlide` — スライドを削除（スライドショー）  
  `{"slideshow": id, "slide": index}`
- `slideshow.removeSlides` — スライドを削除 (複数)（スライドショー）  
  `{"slideshow": id, "slides": [index]}`
- `slideshow.moveSlides` — スライドを並べ替え（スライドショー）  
  `{"slideshow": id, "slides": [index], "before": index}`
- `slideshow.setAudio` — オーディオを設定（スライドショー）  
  `{"slideshow": id, "asset"?: id | null}`
- `slideshow.addAudioClip` — スライドショーにオーディオを追加（スライドショー）  
  `{"slideshow": id, "asset": id}`
- `slideshow.removeAudioClip` — スライドショーのオーディオを削除（スライドショー）  
  `{"slideshow": id, "index": n}`
- `slideshow.setAudioOptions` — スライドショーのオーディオの設定（スライドショー）  
  `{"slideshow": id, "loop"?: bool, "fit"?: bool}`
- `slideshow.setParentalLevel` — ペアレンタルレベルを設定（スライドショー）  
  `{"slideshow": id, "level": null (the disc's level) | 0 (none) | 1-8}`
- `slideshow.setEndAction` — 終了時の動作を設定（スライドショー）  
  `{"slideshow": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `slideshow.setOverride` — 上書きを設定（スライドショー）  
  `{"slideshow": id, "target"?: Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null} (where to go when the title the end action plays is over)`
- `slideshow.setMenuRemote` — リモコンメニューを設定（スライドショー）  
  `{"slideshow": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null} (DVD; "lastMenu" unless it is set)`
- `slideshow.setUserOps` — ユーザー操作を設定（スライドショー）  
  `{"slideshow": id, "prohibited": [op]}`
- `slideshow.list` — スライドショーの一覧（スライドショー）。取り消せない  
  `{}`
- `slideshow.renderStatus` — スライドショーのレンダリングの状態（ファイル ▸ レンダリング）。取り消せない  
  `{"output"?: "folder" | "iso" | "ddp", "path"?: string, "projectCache"?: bool (as build.start's)} → {"slideshows": [{"slideshow": id, "rendered": bool (in that build's cache for the show as it is now: File ▸ Render ▸ Slideshow, or a build; false without "path"), "slides": [bool] (each slide's tile: its Pan & Zoom and the transitions into and out of it rendered there)}]}`

## 25.9 プレイリスト (`playlist`)

- `playlist.create` — プレイリストを作成（プレイリスト）  
  `{"name"?: string, "items"?: [id]}`
- `playlist.addItem` — 項目を追加（プレイリスト）  
  `{"playlist": id, "timeline"?: id, "chapter"?: index (the timeline's chapter to play from, from 0), "slideshow"?: id, "chapterPlaylist"?: id, "entry"?: index (the chapter playlist's item to play from, from 0), "target"?: Link, "at"?: index, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `playlist.moveItem` — 項目を移動（プレイリスト）  
  `{"playlist": id, "from": index, "to": index}`
- `playlist.removeItem` — 項目を削除（プレイリスト）  
  `{"playlist": id, "item": index}`
- `playlist.setEndAction` — 終了時の動作を設定（プレイリスト）  
  `{"playlist": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `playlist.list` — プレイリストの一覧（プレイリスト）。取り消せない  
  `{}`

## 25.10 チャプタープレイリスト (`chapterplaylist`)

- `chapterplaylist.create` — チャプタープレイリストを作成（チャプタープレイリスト）  
  `{"timeline": id, "name"?: string, "chapters"?: [index]}`
- `chapterplaylist.addChapter` — チャプターを追加（チャプタープレイリスト）  
  `{"chapterPlaylist": id, "chapter": index | "chapters": [index, ...], "at"?: index} → {"entry", "entries"} (chapters: in one step, in this order)`
- `chapterplaylist.removeEntry` — エントリーを削除（チャプタープレイリスト）  
  `{"chapterPlaylist": id, "entry": index}`
- `chapterplaylist.moveEntry` — エントリーを移動（チャプタープレイリスト）  
  `{"chapterPlaylist": id, "from": index, "to": index}`
- `chapterplaylist.setParentalLevel` — ペアレンタルレベルを設定（チャプタープレイリスト）  
  `{"chapterPlaylist": id, "level": null (the disc's level) | 0 (none) | 1-8}`
- `chapterplaylist.setEndAction` — 終了時の動作を設定（チャプタープレイリスト）  
  `{"chapterPlaylist": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `chapterplaylist.setOverride` — 上書きを設定（チャプタープレイリスト）  
  `{"chapterPlaylist": id, "target"?: Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `chapterplaylist.setOrder` — 再生の種類を設定（チャプタープレイリスト）  
  `{"chapterPlaylist": id, "order": "sequential" | "random" | "shuffle"}`
- `chapterplaylist.setUserOps` — ユーザー操作を設定（チャプタープレイリスト）  
  `{"chapterPlaylist": id, "prohibited": [op]}`
- `chapterplaylist.list` — チャプタープレイリストの一覧（チャプタープレイリスト）。取り消せない  
  `{}`

## 25.11 メニュー (`menu`)

- `menu.importBluray` — Blu-ray のメニューを読み込み（ファイル ▸ 読み込み）  
  `{"path": string, "subtitlesLater"?: bool (true: the subtitles, the DTS sound and the Dolby Digital of Dolby TrueHD sound are not taken out but returned as subtitleJobs), "beforeMenu"?: bool (true: what the disc plays before its menu comes in too, played first)} → {"menu", "buttons", "timelines": [id], "beforeMenu": [id], "leftOut": [string], "assets": [id], "subtitleTracks", "subtitlesLeftOut": [string], "subtitleJobs": [job]}`
- `menu.setAspect` — メニューの縦横比を設定（メニュー）  
  `{"menu": id, "aspect": "4:3" | "16:9"}`
- `menu.setRichHighlights` — リッチカラーのハイライトを変更（メニュー）  
  `{"menu": id, "on": bool}`
- `menu.addPage` — 新規ページを追加（メニュー）  
  `{"menu": id, "spec"?: MenuSpec (its buttons go on the page)}`
- `menu.replace` — メニューを置換（メニュー）  
  `{"menu": id, "path"?: "menu.psd", "preset"?: string, "spec"?: MenuSpec}`
- `menu.import` — メニューとして読み込み（ファイル ▸ 読み込み）  
  `{"path": "menu.psd", "popup"?: bool, "pageOf"?: id}`
- `menu.fillChapterIndex` — チャプターインデックスを作成（メニュー）  
  `{"menu": id}`
- `menu.fillChapterIndexPages` — 複数ページのチャプターインデックスを作成（メニュー）  
  `{"menu": id}`
- `menu.applyPsd` — PSD をメニューに反映（メニュー）  
  `{"menu": id, "path": "menu.psd"}`
- `menu.applyMotion` — モーションをメニューに反映（メニュー）  
  `{"menu": id, "path": "menu.mp4"}`
- `menu.setUserOps` — メニューのユーザー操作を設定（メニュー）  
  `{"menu": id, "prohibited": ["buttonSelect", ...]}`
- `menu.create` — メニューを作成（メニュー）  
  `{"name"?: string, "popup"?: bool}`
- `menu.setBackground` — 背景を設定（メニュー）  
  `{"menu": id, "color"?: "#RRGGBB", "asset"?: id, "withoutBottomLayer"?: bool, "video"?: id, "seconds"?: 1..21600} (a menu made from a PSD keeps it over the video; "withoutBottomLayer": true with a PSD's "asset" draws it without its bottom layer, black in its place, as Encore leaves such a menu without its video)`
- `menu.setColors` — 色を設定（メニュー）  
  `{"menu": id, "text"?: "#RRGGBB", "highlight"?: "#RRGGBB"}`
- `menu.addButton` — ボタンを追加（メニュー）  
  `{"menu": id, "label": string, "target"?: Link, "rect"?: {"x": int, "y": int, "w": int, "h": int}}`
- `menu.removeButton` — ボタンを削除（メニュー）  
  `{"menu": id, "button": index}`
- `menu.setDefaultButton` — 既定のボタンを設定（メニュー）  
  `{"menu": id, "button": index}`
- `menu.setOverride` — メニューの上書きを設定（メニュー）  
  `{"menu": id, "target": Link | null, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `menu.setPopup` — Blu-ray ポップアップメニューとして設定（メニュー）  
  `{"menu": id, "on": bool}`
- `menu.setPopupBackground` — ポップアップの背景を設定（メニュー）  
  `{"menu": id, "timeline": id | null, "timecode"?: "00;00;10;00"}`
- `menu.setLoops` — ループ回数を設定（メニュー）  
  `{"menu": id, "loops": "once" | "forever" | 2..9999 | null}`
- `menu.setAnimateButtons` — モーションボタンを変更（メニュー）  
  `{"menu": id, "on": bool}`
- `menu.setLoopPoint` — ループポイントを設定（メニュー）  
  `{"menu": id, "timecode": "00;00;02;00" | null}`
- `menu.setAudio` — メニューのオーディオを設定（メニュー）  
  `{"menu": id, "asset": id | null}`
- `menu.setEndAction` — メニューの終了時の動作を設定（メニュー）  
  `{"menu": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `menu.setDuration` — メニューの長さを設定（メニュー）  
  `{"menu": id, "seconds": 1..64800 | null}`
- `menu.setColorSet` — メニューのカラーセットを設定（メニュー）  
  `{"menu": id, "group": 1..2 (3 only on a menu that has a button in group 3, made before), "selected"?: "#RRGGBB", "activated"?: "#RRGGBB"}`
- `menu.setButtonOffset` — ボタンの番号のオフセットを設定（メニュー）  
  `{"menu": id, "offset": 0..35}`
- `menu.setAutoRoute` — ボタンのルートを自動設定（メニュー）  
  `{"menu": id, "on": bool}`
- `menu.list` — メニューの一覧（メニュー）。取り消せない  
  `{}`
- `menu.replaceColorSet` — メニューのカラーセットを置換（メニュー）  
  `{"menu": id, "colorSet": {"groups": [{"selected": [r, g, b], "activated": [r, g, b], "selectedOpacity"?: 0..100, "activatedOpacity"?: 0..100, "sameActivated"?: bool, "more"?: [{"selected": [r, g, b], "selectedOpacity"?: 0..100, "activated": [r, g, b], "activatedOpacity"?: 0..100} x 2]} x 2 (Encore's; the menu keeps its third, or x 3 to change it on a menu that has a button in group 3, made before)], "normal"?: {"color": [r, g, b], "opacity": 0..100}, "normalMore"?: [{"color": [r, g, b], "opacity": 0..100} x 2]} | null (automatic), "menuDefault"?: bool (on the project's Menu Default, which "colorSet" becomes for every menu on it; without "colorSet" the menu takes it), "colorSetName"?: string (on that named set of the project, shared the same way; not with "menuDefault")}`
- `menu.addText` — テキストを追加（メニュー）  
  `{"menu": id, "text": string, "x": n, "y": n, "size"?: 8..200, "color"?: "#RRGGBB", "vertical"?: bool (vertical text), "boxWidth"?: 16..4096 (paragraph text's width), "font"?: string | null, "fontStyle"?: string | null, and the character settings of menu.setText (bold, align, tracking, …)}`
- `menu.placeText` — テキストを配置（メニュー）  
  `{"menu": id, "text": MenuText (a text object as a project keeps it: a Library text item), "x"?: n, "y"?: n (its top left corner; else its own)}`
- `menu.setText` — テキストを変更（メニュー）  
  `{"menu": id, "index": n, "text"?: string, "x"?: n, "y"?: n, "size"?: 8..200, "color"?: "#RRGGBB" | null, "font"?: string | null, "fontStyle"?: string | null, "bold"?: bool, "italic"?: bool, "underline"?: bool, "strikethrough"?: bool, "caps"?: "normal" | "all" | "small", "align"?: "left" | "center" | "right" | "justify", "tracking"?: -1000..1000, "linePitch"?: 1..1000 | null (auto, 120 % of the size), "leading"?: -100..200, "kerning"?: true (metrics) | false | -1000..1000 (1/1000 em), "baseline"?: -100..100, "verticalScale"?: 1..1000, "horizontalScale"?: 1..1000, "script"?: "normal" | "superscript" | "subscript", "antialias"?: "none" | "crisp" | "strong" | "smooth" | "sharp", "tsume"?: 0..100, "mojikumi"?: "none" | "punctuationHalf" | "lineEndHalf" | "lineEndFull" | "punctuationFull", "kinsoku"?: "none" | "weak" | "strong", "kinsokuMethod"?: "pushInFirst" | "pushOutFirst" | "pushOutOnly", "hangingPunctuation"?: bool, "vertical"?: bool, "boxWidth"?: 16..4096 | null, "boxHeight"?: 16..4096 | null (a paragraph text's height: the lines past it are not drawn), "from"?: n, "to"?: n (characters from..to of the text, counted in characters: size, color, font, fontStyle, bold, italic, underline, strikethrough, caps, tracking and baseline are set for them alone, null going back to the text's; the other fields for the whole text. Without them those fields are set for every character)}`
- `menu.setLabelFont` — ボタンのテキストのフォントを設定（メニュー）  
  `{"menu": id, "font": string | null}`
- `menu.removeText` — テキストを削除（メニュー）  
  `{"menu": id, "index": n}`
- `menu.threadText` — 文字を別の枠へ続ける（メニュー）  
  `{"menu": id, "index": n (a horizontal paragraph text, or the last frame of a threaded text), "to"?: n (a paragraph text of its own: its text goes on at the end, on a line of its own; else a new frame of the same size), "x"?: n, "y"?: n (the new frame's top left corner; else to the right of the frame, or under it)}`
- `menu.unthreadText` — 枠のつながりを外す（メニュー）  
  `{"menu": id, "index": n (any frame of the threaded text)} → {"removed": [n] (the empty frames that went, by their index before)}`
- `menu.setShadow` — ドロップシャドウを設定（オブジェクト）  
  `{"menu": id, "text" | "button" | "graphic": index, "shadow": {"color"?: "#RRGGBB", "opacity"?: 0..100, "angle"?: 0..359, "distance"?: 0..100, "size"?: 0..100, "spread"?: 0..100} | null}`
- `menu.applyStyle` — スタイルを適用（オブジェクト）  
  `{"menu": id, "text" | "button" | "graphic": index, "style": {"size"?, "color"?, "font"?, "fontStyle"?, "bold"?, … (the character settings of menu.setText), "shadow"?: {…} | null, "effects"?: {…} | null (an image's or a shape's layer effects)}}`
- `menu.styleOf` — スタイルを取り出す（オブジェクト）。取り消せない  
  `{"menu": id, "text" | "button" | "graphic": index}`
- `menu.orient` — 反転 / 回転（オブジェクト）  
  `{"menu": id, "texts"?: [index], "buttons"?: [index], "graphics"?: [index], "flip"?: "horizontal" | "vertical", "rotate"?: 90 | 180 | 270}`
- `menu.setAngle` — 角度を設定（オブジェクト）  
  `{"menu": id, "texts"?: [index], "graphics"?: [index], "buttons"?: [index], "degrees": number (clockwise, in steps of 0.1°)}`
- `menu.addGuide` — ガイドを追加（メニュー）  
  `{"menu": id, "orientation": "horizontal" | "vertical", "position": n}`
- `menu.moveGuide` — ガイドを移動（メニュー）  
  `{"menu": id, "index": n, "position": n}`
- `menu.removeGuide` — ガイドを削除（メニュー）  
  `{"menu": id, "index": n}`
- `menu.clearGuides` — ガイドを消去（メニュー）  
  `{"menu": id}`
- `menu.setLayer` — レイヤーの表示 / ロックを設定（メニュー）  
  `{"menu": id, "kind": "button" | "text" | "graphic", "index": n, "hidden"?: bool (not true for a button that draws a button set of the menu's PSD), "locked"?: bool}`
- `menu.setPsdLayerHidden` — レイヤーの表示を変更（メニュー）  
  `{"menu": id, "layer"?: id (a layer of the menu's PSD by its PSD layer id: no button set, page group, or (=n) layer in a button set), "name"?: string (without "layer": the topmost such layer of that name), "hidden": bool} → {"layer": id}`
- `menu.setPsdLayerLocked` — レイヤーのロックを変更（メニュー）  
  `{"menu": id, "layer"?: id (a layer or group of the menu's PSD by its PSD layer id: no (=n) layer in a button set), "name"?: string (without "layer": the topmost such layer of that name), "locked": bool} → {"layer": id}`
- `menu.movePsdLayers` — 移動（メニュー）  
  `{"menu": id, "layers": [{"layer": id (a layer of the menu's PSD by its PSD layer id: no group, drawing something, not locked nor in a locked group (in a button set: by the set's lock only)), "x": n, "y": n, "width": n, "height": n (the box its own box is moved and stretched onto, in the PSD's pixels: 1 to 8192 a side, at most 16384 off the canvas's corner)}]} → {"layers": [id], "buttons": [index] (the buttons fitted to their sets again)}`
- `menu.scalePsdLayers` — 拡大・縮小（メニュー）  
  `{"menu": id, "layers": [{"layer": id (a layer of the menu's PSD by its PSD layer id: no group, drawing something, not locked nor in a locked group (in a button set: by the set's lock only)), "x": n, "y": n, "width": n, "height": n (the box its own box is moved and stretched onto, in the PSD's pixels: 1 to 8192 a side, at most 16384 off the canvas's corner)}]} → {"layers": [id], "buttons": [index] (the buttons fitted to their sets again)}`
- `menu.deletePsdLayers` — オブジェクトをクリア（メニュー）  
  `{"menu": id, "layers": [id] (layers of the menu's PSD by their PSD layer ids: no group, drawing something, not its bottom layer, not all that a button set draws, not locked nor in a locked group (in a button set: by the set's lock only))} → {"layers": [id], "buttons": [index] (the buttons fitted to the layers left in their sets)}`
- `menu.convertPsdLayersToButtons` — ボタンに変換 (複数)（メニュー）  
  `{"menu": id, "layers": [id] (layers of the menu's PSD by their PSD layer ids: in no button set nor (#) group, no group, (+) or (#) layer, not the locked bottom layer, not locked nor in a locked group (in a button set: by the set's lock only); hidden, (=n), (%), clipped ones and bases of clipped ones as Encore makes them)} → {"buttons": [index] (the new buttons, the lowest layer's first)}`
- `menu.convertPsdLayersToReplacementLayers` — 置換レイヤーに変換 (複数)（メニュー）  
  `{"menu": id, "layers": [id] (layers of the menu's PSD by their PSD layer ids: in a button set or not, no group, (+), (#) or (!) layer, no (=n) or (%) layer of a set, not the locked bottom layer, not locked nor in a locked group (in a button set: by the set's lock only))} → {"layers": [id]}`
- `menu.replacePsdLayer` — 置換（メニュー）  
  `{"menu": id, "layer": id (a replacement layer of the menu's PSD by its PSD layer id: (!) in its name, or made one), "asset": id (a still)} → {"asset": id (the menu's PSD written again with it), "place": [x, y, w, h] (where the still is in the PSD)}`
- `menu.addImage` — 画像を配置（メニュー）  
  `{"menu": id, "asset": id, "x"?: n, "y"?: n, "w"?: n, "h"?: n, "opacity"?: 1..100}`
- `menu.placePsdButton` — PSD のボタンを配置 (ライブラリのボタン)（メニュー）  
  `{"menu": id, "path": "button.psd", "x"?: n, "y"?: n (the PSD's top left goes there; both left out: down then across from the title-safe corner, clear of the buttons)} → {"graphic": index, "button": index}`
- `menu.addShape` — シェイプを配置（メニュー）  
  `{"menu": id, "shape": "rectangle" | "roundedRectangle" | "ellipse", "color"?: "#RRGGBB", "x"?: n, "y"?: n, "w"?: n, "h"?: n, "opacity"?: 1..100}`
- `menu.placeLayers` — レイヤーを配置 (ライブラリのレイヤーセット / 置換レイヤー)（メニュー）  
  `{"menu": id, "graphics": [a menu graphic (as the project file holds it), ...] (bottom first), "x"?: n, "y"?: n (the top left of them all goes there; left out: where they were)} → {"graphics": [index, ...]}`
- `menu.setEffects` — レイヤー効果を設定（オブジェクト）  
  `{"menu": id, "graphic" | "text" | "button": index (an image or a shape / a text / a button's text), "effects": {"stroke"?: {"size", "color": [r, g, b], "opacity"}, "outerGlow"? / "innerGlow"?: {"size", "spread", "color", "opacity"}, "bevel"?: {"size", "angle", "highlight", "shadow"}, "overlay"?: {"color", "opacity"}} | null (none)}`
- `menu.setGraphic` — グラフィックを変更（メニュー）  
  `{"menu": id, "index": n, "x"?: n, "y"?: n, "w"?: n, "h"?: n, "color"?: "#RRGGBB", "shape"?: string, "asset"?: id, "opacity"?: 1..100, "replacement"?: bool (Encore's replacement layer)}`
- `menu.moveGraphic` — グラフィックの順序を変更（メニュー）  
  `{"menu": id, "from": n, "to": n}`
- `menu.convertToButton` — ボタンに変換（メニュー）。Ctrl+B（Mac は ⌘B）  
  `{"menu": id, "text"?: n, "graphic"?: n}`
- `menu.convertToObject` — オブジェクトに変換（メニュー）  
  `{"menu": id, "button": n}`
- `menu.removeGraphic` — グラフィックを削除（メニュー）  
  `{"menu": id, "index": n}`
- `menu.pasteObjects` — 貼り付け（編集）  
  `{"menu": id, "texts"?: [a text object (as the project file holds it)], "graphics"?: [a menu graphic (as the project file holds it)], "psdLayers"?: [{"menu": id, "layer": PSD layer id} (a layer of that menu's PSD, as the menu draws it on its canvas: a PNG of it is written into the folder of the project's menu files and placed as an image)], "dx"?: n, "dy"?: n (how far right and down of where they were, in frame pixels; all kept in the frame together), "from"?: id (the menu the texts, graphics and layers were copied from: on a DVD's menu of the other shape they are as wide on the screen, their places across from the left edge of the top one and their widths 3/4 onto 16:9, 4/3 onto 4:3), "fromWidescreen"?: bool (whether the menu they were copied on was 16:9 when they were copied, for the same: else 'from''s shape now; M6.1512: also for a menu gone since), "left"?: n (that left edge, in frame pixels: of a button pasted with them, which is over them; else the last text's, else the last graphic's, else that of the top layer in its PSD)} → {"texts": [index], "graphics": [index] (the graphics', then the layers' images), "left": n | null (the left edge they were widened about, on a menu of the other shape)}`
- `menu.pasteButtons` — ボタンを貼り付け（編集）  
  `{"menu": id, "buttons": [{"label": string, "rect": {"x": int, "y": int, "w": int, "h": int}, "target"?: Link, "autoActivate"?: bool, "button"?: Button (the whole button copied, as a project saves it; placed at rect)}]}`
- `menu.removeButtons` — ボタンを削除 (複数)（編集）  
  `{"menu": id, "buttons": [index]}`
- `menu.reorderButtons` — ボタンの番号を並べ替え（メニュー）  
  `{"menu": id, "order": [index]}`
- `menu.arrangeButtons` — 重ね順（オブジェクト）  
  `{"menu": id, "buttons": [index], "arrange": "front" | "forward" | "backward" | "back"}`
- `menu.alignButtons` — 整列（オブジェクト）  
  `{"menu": id, "buttons": [index], "align": "left" | "center" | "right" | "top" | "middle" | "bottom", "safeArea"?: bool}`
- `menu.distributeButtons` — 分布（オブジェクト）  
  `{"menu": id, "buttons": [index], "axis": "horizontal" | "vertical", "safeArea"?: bool}`

## 25.12 ボタン (`button`)

- `button.setLabelOffset` — ボタンのテキストの位置を設定（ボタン）  
  `{"menu": id, "button": index, "x": int, "y": int} (the offset from where it was; outside the button, the button grows)`
- `button.setThumbnailOffset` — ボタンのビデオサムネイルの位置を設定（ボタン）  
  `{"menu": id, "button": index, "x": int, "y": int} (the offset from where it was; outside the button, the button grows)`
- `button.setThumbnailArea` — ボタンのビデオサムネイルの範囲を設定（ボタン）  
  `{"menu": id, "button": index, "area": {"x": int, "y": int, "w": int, "h": int}} (frame coordinates, inside the button)`
- `button.setRect` — ボタンの位置と大きさを設定（ボタン）  
  `{"menu": id, "button": index, "rect": {"x": int, "y": int, "w": int, "h": int}}`
- `button.setLink` — リンクを設定（ボタン）  
  `{"menu": id, "button": index, "target": Link}`
- `button.setStreams` — ボタンのオーディオ / 字幕を設定（ボタン）  
  `{"menu": id, "button": index, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `button.setKind` — ボタンの種類を設定（ボタン）  
  `{"menu": id, "button": index, "kind": "normal" | "chapter" | "next" | "previous" | "main"}`
- `button.setTextSubpicture` — テキストサブピクチャの作成を設定（ボタン）  
  `{"menu": id, "button": index, "on": bool}`
- `button.createSubpicture` — サブピクチャを作成（ボタン）  
  `{"menu": id, "buttons": [index, ...]}`
- `button.pasteSubpicture` — サブピクチャとして貼り付け（編集）。Shift+Ctrl+V（Mac は ⇧⌘V）  
  `{"menu": id, "button": index, "graphic"?: a menu graphic (as the project file holds it), "psdLayer"?: {"menu": id, "layer": PSD layer id} (one of the two: a layer of a menu's PSD, as the menu draws it)}`
- `button.setSubpicture` — ボタンのサブピクチャを設定（ボタン）  
  `{"menu": id, "button": index, "path": "highlight.png" | null}`
- `button.setTransition` — ボタンのトランジションを設定（ボタン）  
  `{"menu": id, "button": index, "asset": video asset id | null}`
- `button.setOverride` — ボタンの上書きを設定（ボタン）  
  `{"menu": id, "button": index, "target": Link | null, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `button.setLabel` — ラベルを設定（ボタン）  
  `{"menu": id, "button": index, "label": string}`
- `button.setRoutes` — ボタンのルートを設定（ボタン）  
  `{"menu": id, "button": index, "up"?: n, "down"?: n, "left"?: n, "right"?: n}`
- `button.setName` — ボタンの名前を設定（ボタン）  
  `{"menu": id, "button": index, "name": string}`
- `button.setNameOptions` — ボタンの名前の同期を設定（ボタン）  
  `{"menu": id, "button": index, "syncName"?: bool, "nameFromLink"?: bool}`
- `button.setHighlightGroup` — ボタンのハイライトグループを設定（ボタン）  
  `{"menu": id, "button": index, "group": 1..2 (3 only on a menu that has a button in group 3, made before)}`
- `button.setAutoActivate` — 自動で決定を設定（ボタン）  
  `{"menu": id, "button": index, "on": bool}`
- `button.setLabelFormat` — ボタンのテキストの書式を設定（ボタン）  
  `{"menu": id, "button": index, "fontStyle"?: string | null, "bold"?: bool, "italic"?: bool, "underline"?: bool, "strikethrough"?: bool, "caps"?: "normal" | "all" | "small", "align"?: "left" | "center" | "right" | "justify", "tracking"?: -1000..1000, "linePitch"?: 1..1000 | null (auto, 120 % of the size), "leading"?: -100..200, "kerning"?: true (metrics) | false | -1000..1000 (1/1000 em), "baseline"?: -100..100, "verticalScale"?: 1..1000, "horizontalScale"?: 1..1000, "script"?: "normal" | "superscript" | "subscript", "antialias"?: "none" | "crisp" | "strong" | "smooth" | "sharp", "tsume"?: 0..100, "mojikumi"?: "none" | "punctuationHalf" | "lineEndHalf" | "lineEndFull" | "punctuationFull", "kinsoku"?: "none" | "weak" | "strong", "kinsokuMethod"?: "pushInFirst" | "pushOutFirst" | "pushOutOnly", "hangingPunctuation"?: bool}`
- `button.setRects` — ボタンを移動（ボタン）  
  `{"menu": id, "rects": [{"button": index, "rect": {"x": int, "y": int, "w": int, "h": int}}]}`

## 25.13 メニューのカラーセット (`menucolorset`)

- `menucolorset.save` — 新規メニューカラーセット（メニュー）  
  `{"name": string, "colorSet": a colour set (as menu.replaceColorSet takes; 3 groups, a set from before, keep the third with it)}`
- `menucolorset.delete` — メニューのカラーセットを削除（メニュー）  
  `{"name": string}`
- `menucolorset.export` — メニューのカラーセットを書き出し（メニュー）。取り消せない  
  `{"path": string, "colorSet": a colour set, "name"?: string (the set's name in an Encore file)} (an Encore colour set file, .cs; DiscCraft's own when the path ends in .dcmenucolors)`
- `menucolorset.read` — メニューのカラーセットを読み込み（メニュー）。取り消せない  
  `{"path": string} (an Encore colour set file, .cs, or DiscCraft's own, .dcmenucolors) -> {"colorSet": a colour set, "name": the file's name without its extension}`

## 25.14 ライブラリ (`library`)

- `library.list` — ライブラリの項目（ライブラリ）。取り消せない  
  `{}`
- `library.newMenu` — ライブラリから新規メニュー（ライブラリ）  
  `{"preset"?: string, "spec"?: MenuSpec, "name"?: string, "base"?: string, "labels"?: [string], "popup"?: bool}`
- `library.place` — ライブラリのボタンを配置（ライブラリ）  
  `{"menu": id, "preset"?: string, "button"?: ButtonSpec, "label"?: string, "x"?: n, "y"?: n (the button's centre, frame pixels: where it was dropped; left out: down then across from the title-safe corner, clear of the buttons)}`
- `library.chapterIndex` — チャプターインデックスを作成（メニュー）  
  `{"timeline": id, "name": string, "perPage"?: count, "labels"?: [string], "previous"?: string, "next"?: string}`
- `library.setBackground` — ライブラリの背景を設定（ライブラリ）  
  `{"menu": id, "preset": string}`

## 25.15 ファーストプレイとタイトルボタン (`nav`)

- `nav.setFirstPlay` — ファーストプレイを設定（ナビゲーション）  
  `{"target": Link}`
- `nav.setFirstPlayOverride` — ディスクの上書きを設定（ディスク）  
  `{"target": Link | null, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `nav.setTitleRemote` — タイトルボタンを設定（ナビゲーション）  
  `{"target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}`
- `nav.setMainTimeline` — メインのタイムラインを設定（ディスク）  
  `{"target": a timeline or a chapter playlist Link (its chapter or entry is dropped)}`

## 25.16 フローチャート (`flowchart`)

- `flowchart.moveNode` — フローチャートのノードを移動（フローチャート）  
  `{"node": item id | 0 (the disc), "x": 0..100000, "y": 0..100000}`
- `flowchart.link` — リンクを設定（フローチャート）  
  `{"command": a link command's id, "params": its params, "node": the item it links to}`
- `flowchart.arrange` — 自動レイアウト（フローチャート）  
  `{"node"?: item id | 0 (the disc); without it, every node}`

## 25.17 ディスク (`disc`)

- `disc.setName` — ディスクの名前を設定（ディスク）  
  `{"name": string}`
- `disc.setRomContent` — ROM コンテンツのフォルダーを設定（ディスク）  
  `{"path": string | null}`
- `disc.setLabel` — ディスクのラベルを設定（ディスク）  
  `{"path": string | null}`
- `disc.setDescription` — ディスクの説明を設定（ディスク）  
  `{"description": string}`
- `disc.setUserOps` — ディスクのユーザー操作を設定（ディスク）  
  `{"prohibited": ["fastForward", ...]}`
- `disc.setAudio` — ディスクのオーディオを設定（ディスク）  
  `{"track": 1..8 | null}`
- `disc.setAudioLanguage` — ディスクのオーディオの言語を設定（ディスク）  
  `{"language": "ja" | null}`
- `disc.setLayerBreak` — レイヤーブレークを設定（ディスク）  
  `{"timeline": id, "time": ticks | "timecode": "00;45;12;15"} | {"timeline": null} (automatic)`
- `disc.setSubtitle` — ディスクの字幕を設定（ディスク）  
  `{"track": 1..32 | "off" | null}`
- `disc.setKind` — ディスクの種類を設定（ディスク）  
  `{"kind": "dvd"|"bluRay" (a DVD made a Blu-ray takes Encore's Blu-ray video, 1080i59.94 or 1080i50 in H.264, when its own is SD with the automatic codec and it never was a Blu-ray; one it had stays), "video"?: as disc.setBlurayVideo's (with "bluRay": the Blu-ray video taken in place of that, as the Project Settings dialog gives it; the menus move once, onto its frame)}`
- `disc.setStandard` — テレビ方式を設定（ディスク）  
  `{"standard": "ntsc"|"pal"}`
- `disc.setAspect` — 縦横比を設定（ディスク）  
  `{"aspect": "4:3"|"16:9"}`
- `disc.setBlurayVideo` — Blu-ray のビデオを設定（ディスク）  
  `{"video": "sd"|"1080p23.976"|"1080p24"|"1080i59.94"|"1080i50"|"1440p23.976"|"1440p24"|"1440i59.94"|"1440i50"|"720p59.94"|"720p50"|"720p23.976"|"720p24"}`
- `disc.matchSourceFrameRate` — 素材と同じフレームレート（ディスク）  
  `{"asset": id (a video asset)}`
- `disc.setBlurayCodec` — Blu-ray のコーデックを設定（ディスク）  
  `{"codec": "auto"|"h264"|"mpeg2"}`
- `disc.setBlurayRejectAudioTail` — Blu-ray の音声を途中で切らない（ディスク）  
  `{"on": bool}`
- `disc.setBlurayRequireFlacLpcm` — FLAC は LPCM のみ許可（ディスク）  
  `{"on": bool}`
- `disc.setBluraySourceVideoOnly` — トランスコードを選ばない限り Blu-ray の元の映像を維持（ディスク）  
  `{"on": bool}`
- `disc.setCapacity` — 容量を設定（ディスク）  
  `{"capacity": "dvd5"|"dvd9"|"bd25"|"bd50"|"bd100"|"bd128"|{"custom":{"bytes":n}}}`
- `disc.setParentalLevel` — ペアレンタルレベルを設定（ディスク）  
  `{"level": 0..8}`
- `disc.setRegions` — リージョンを設定（ディスク）  
  `{"regions": [1..8]}`
- `disc.setMenuOptions` — メニューの環境設定を変更（編集 ▸ 環境設定）  
  `{"vertical"?: bool, "verticalWrap"?: bool, "verticalWrapMode"?: "same" | "next", "horizontal"?: bool, "horizontalWrap"?: bool, "horizontalWrapMode"?: "same" | "next", "excludeNextPrevious"?: bool, "syncButtonNames"?: bool, "nameButtonsFromLinks"?: bool}`
- `disc.usage` — ディスクの使用量を見積もる（ディスク）。取り消せない  
  `{}`
- `disc.forgetFit` — 元のビットレートに戻す（ディスク）。取り消せない  
  `{} → {"forgot": bool (false: the rates of the project as it is were not lowered)} (M6.1616: takes back the lower rates that a build again to fit, build.start's "fit", gave the project as it is, disc.usage's fittedBytes: the next estimate and build work out the usual rates, and the video is converted at them again)`

## 25.18 Blu-ray のディスク (`bluray`)

- `bluray.playlists` — Blu-ray のプレイリスト（ファイル ▸ 読み込み）。取り消せない  
  `{"path": string (a drive, a disc folder, BDMV, .mpls)} → {"folder", "title", "main", "playlists": [{"playlist", "seconds", "chapters", "clips", "audio", "subtitles", "missing"?, "hevc"?, "error"?}]}`

## 25.19 FilmCraft (`filmcraft`)

- `filmcraft.sequences` — FilmCraft プロジェクトのシーケンス（タイムライン）。取り消せない  
  `{"path": string (.fcproj)}`

## 25.20 プロジェクトプレビュー (`preview`)

- `preview.open` — プレビューを開く（プレビュー）。取り消せない  
  `{"path"?: "a built disc: its VIDEO_TS folder, the folder holding BDMV (one that holds a VIDEO_TS too: the disc of the project's kind), a disc image (.iso) or a DDP image's folder, read in place (without it, from the project without building)", "menu"?: the VMGM's PGCN, "button"?: n (with menu, the button selected; from 1), "title"?: n, "chapter"?: n, "from"?: {"menu"|"timeline"|"slideshow"|"chapterPlaylist": id} (an item of the project, in place of menu and title, also one that is left off the disc; menu, title and from are refused for a built Blu-ray, which plays from its First Play), "parentalLevel"?: 1..8 (the player's parental level; a built Blu-ray reads it as an age in PSR13), "audioLanguage"?: "en" and so on (a built Blu-ray: the player's audio language), "subtitleLanguage"?: the same for subtitles, "country"?: "JP" and so on (the player's country, ISO 3166, which picks a DVD parental block's version; default US)}`
- `preview.key` — リモコンのキー（プレビュー）。取り消せない  
  `{"key": "up"|"down"|"left"|"right"|"enter"|"finish" (what plays has ended: a title, or one play of a menu)|"menu"|"title"|"next"|"previous"|"1" to "9" (the menu's button of that number, pressed)}`
- `preview.chapter` — チャプターへ移動（プレビュー）。取り消せない  
  `{"chapter": n, "played"?: bool (the title has played on into it), "player"?: bool (the player goes there by itself, not the viewer: also where the disc prohibits it)}`
- `preview.streams` — オーディオと字幕を選択（プレビュー）。取り消せない  
  `{"audio"?: 1..8, "subtitle"?: 1..32 | "off", "player"?: bool (the player's own choice, not the viewer's: also where the disc prohibits it)}`
- `preview.state` — プレビューの状態（プレビュー）。取り消せない  
  `{"next"?: "end" | n (where the disc goes on by itself: the state when the title or the menu that plays has played to its end, or the title into its chapter n; the preview stays where it is) | ["end" | n, …] (16 at most: one after the other, the state after the last)} → {…, "prohibited": [names, as disc.setUserOps takes them] (what the disc prohibits where it is: those keys do nothing), "menuPlay": {"play": n (goes up with every play of a menu), "from": seconds (where in the menu the play starts: 0, or its loop point), "seconds": s | null (where it ends: "finish" is what comes then; null: the menu stays until a button is pressed)} | null (no menu, or a built disc)}`
- `preview.close` — プレビューを閉じる（プレビュー）。取り消せない  
  `{}`

## 25.21 ビルド (`build`)

- `build.start` — ビルド（ファイル）。取り消せない  
  `{"output": "folder" | "iso" | "ddp" (DVD only), "path": string, "cache"?: string, "projectCache"?: bool (false: the transcodes of a saved project are kept beside the output, not beside the project), "audioLanguage"?: "ja", "fit"?: bool (true: a disc that comes out larger than the capacity is built again, at most twice, with lower rates for the video DiscCraft converts at a rate of its own, when they make it fit; the lower rates stay for the project as it is, see disc.usage's fittedBytes and disc.forgetFit)} → {"output": string, "titles": n, "chapters": n, "totalBytes": n, "seconds": n, "layerBreak": sector or null, "leftOff": [{"kind", "id", "name"}] (what is not on the disc, as nothing leads to it and it would stop the build), "otherDiscs": [string] (a folder's: the other kind's disc made before in the same folder, left as it is: a Blu-ray's BDMV and CERTIFICATE beside a DVD, a DVD's VIDEO_TS and AUDIO_TS beside a Blu-ray), "problems": [{"code", "message"}] (the errors of project.check the disc was built with all the same: a link that leads to nothing, say; ask project.check before a build to have them first; then what the build found making the titles' video that a player may not play right: timelineBitrateTooHigh, a clip DiscCraft converted at a bit rate of its own that a Blu-ray player may not have in time; and discTooLarge: the disc was made, but takes more bytes as it is written, its file system too, than the capacity the project has; and videoKeptOver: a clip's video came out over its bit rate and was not converted again to keep to it, as the cache's drive had no room for another copy of it, so the disc may be larger than estimated (its message says the bytes the drive needs free for that); a later build converts it again once the drive has the room), "fit": {"overBytes", "takenOffBytes", "bitrateBefore", "bitrateAfter"} or null (with discTooLarge: lower rates that would make it fit, what is taken off the room the titles have and the rate of the video DiscCraft converts at a rate of its own before and after, in bit/s; build again with "fit": true to have them; null for a disc that fits, and where lower rates would not make it fit: no video converted at a rate DiscCraft works out, the rates at their least; a DVD image or DDP image larger than a dual-layer DVD is not made: the build ends with an error that says its size, and "fit": true builds it again at lower rates as well when they make it fit), "fittedBytes": n (what the rates were lowered to take off the disc after a build that came out too large; 0: the usual rates), "rebuilt": n (with "fit": how many times the disc was built again at lower rates)}`
- `build.transcode` — 今すぐトランスコード（ファイル ▸ トランスコード）。取り消せない  
  `{"output": "folder" | "iso" | "ddp" (DVD only), "path": string, "cache"?: string, "projectCache"?: bool (as build.start's), "asset"?: id (only the timelines that use that asset; without it, the whole project)}`
- `build.revert` — オリジナルに戻す（ファイル ▸ トランスコード）。取り消せない  
  `{"output": "folder" | "iso" | "ddp" (DVD only), "path": string, "cache"?: string, "projectCache"?: bool (as build.start's), "asset": id, or "assets": [id] (several at once, as Encore's of the assets chosen: the rates are worked out once)} → {"removed": the number of files removed}`
