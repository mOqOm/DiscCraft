# 26. Screen Reference

[Contents](README.md) · Previous: [25. Command Reference](25-commands.md#25-command-reference)

> **In this chapter**
>
> - Look up any control, choice, tip or name the window shows, and what it does

Every control of the window that the chapters before name only in passing, with what it does: the toggles and buttons
of each panel, the choices of each list, the tips that appear when the pointer rests on a control, and the names
DiscCraft gives items that have none of their own. The words are those of the screen (in English when the interface is
in English); ‹ › marks what DiscCraft fills in (a name, a number, a path). A screen reader reads the tip of a button
that shows only a picture or a symbol as its name. A row of a list or a tree, a slide, a recent project, a box of the
Flowchart, a button or a text on the menu in the Menu Viewer, and a clip, a subtitle or a chapter point of the Timeline
it reads by what is seen there: the name and the kind (**Main, Timeline**, **Slide ‹n›**), whether it is chosen and
whether a folder is open. What of these has the keyboard is outlined in the colour of the panel being worked in,
after a key (not after a click). Each list is one stop of Tab, and the window's keys work on its chosen rows as after
a click; the keys of the lists are in
[19.6 Lists and Slides](19-shortcuts.md#196-lists-and-slides). The messages of the status bar are
in [23.5 Messages](23-troubleshooting.md#235-messages), the problems of the project check in
[12.1 Problems and What to Do](12-check.md#121-problems-and-what-to-do).

## 26.1 Project Panel

| Item | What it does |
|---|---|
| **▽** at the bottom left (**▼** while a kind is hidden) | **Toggle the kinds of items shown**: a menu of the kinds (**Assets**, **Menus**, **Timelines**, **Slideshows**, **Playlists**, **Chapter Playlists**); the list has those with a check mark |
| **Show / Hide Columns** | The right-click menu of the column headings: each column on or off |
| **DVD Transcode Settings** / **Blu-ray Transcode Settings** (columns) | The quality preset each asset is transcoded with for a DVD and for a Blu-ray ([Transcode Settings](05-assets.md#transcode-settings)) |
| The size column | **Estimated size on the disc after the build** |
| The type column | **Video file**, **Audio file**, **Image file**, **Subtitle file**, **Other file** |
| Properties with nothing chosen | **Nothing selected** |
| Properties with a folder chosen | **Folder** and its **Name:** |
| The columns hidden at first | **Dimensions**, **Media Category**, **Description**, **File Path** and **Bitrate**: turn them on with **Show / Hide Columns** |
| **N/A** in the transcode columns | A picture, a subtitle file or another file: nothing is transcoded |
| The chapters under a selected timeline | Columns **Chapter**, **Name**, **Timeline**, **Chapter In** (where it starts) and **Poster** (its poster frame); a click selects the chapter |
| A double-click or Enter on an item | Opens it in its viewer, also when it was chosen already: a timeline in the Timeline Viewer, a menu in the Menu Viewer, a slideshow in the Slideshow Viewer, a chapter playlist in the Chapter Playlist Viewer, a playlist in Properties. An asset is chosen, and the preview at the top shows it. A double-click in the Menus and Timelines panels opens a menu or a timeline the same way. A timeline and a slideshow bring the Monitor forward too, as in Encore, and so does **Open** in the right-click menu. A click, a right-click or the arrow keys only choose an item: the viewers stay as they are, as in Encore |
| A folder's row | A click chooses it (a right-click too); a double-click or Enter opens or closes it, and so does a click on its triangle (**▸** / **▾**), which chooses nothing. **Edit ▸ Rename** (Alt+Ctrl+R) or its **Rename…** gives it a name, typed in the row; Delete or its **Clear** takes it away with what is in it (Undo puts it all back). While something outside the folder uses an asset in it, nothing goes, and the status bar says **Cannot delete ‹folder›: ‹user› uses ‹asset›, which is in it.** Drag it onto another folder to put it in there. **Copy** and **Duplicate** are not for a folder |
| Where new items go | **File ▸ New ▸ Folder…** (Shift+Ctrl+N, while the Project panel is the one in use), a new menu, timeline, slideshow or playlist and an imported asset go inside the chosen folder, or beside the chosen item; at the top with nothing chosen |
| A new folder's name | **File ▸ New ▸ Folder…** and the right-click's **New ▸ Folder…** ask for it first, as in Encore: the **New Folder Name** dialog, its **New Folder Name** field holding **Untitled Folder** (**Untitled Folder 2** and so on when a folder there has that name), chosen. **OK** or Enter makes the folder (with the field empty, that name), **Cancel** or closing makes none |
| The order of folders | As in Encore, a folder is sorted with the other items by the sorted column, not before them; what is in it is listed under it, indented, in the same order |
| Dragging rows | Onto a folder's row: into that folder. Onto an item's row: into the folder that item is in. Onto the empty part of the panel: to the top |
| Several rows | Ctrl+click adds a row or takes it away, Shift+click chooses the rows from the one clicked last, folders too (with the keyboard: Shift with ↑ / ↓, and Ctrl+Space). A click on one of them leaves them chosen. Delete, a drag and **Move to Folder** take them all. **Edit ▸ Select All** (Ctrl+A) chooses every row shown and **Deselect All** (Shift+Ctrl+A) none. Above the list: **‹n› items selected**; rows of different kinds show **Mixed Selection** and **Objects of different types are selected** in Properties. Rows of one kind share one sheet there, the one clicked last's: a field they differ in reads **<< ‹n› Values >>** (a description reads **<< Multiple Values >>**, a drop-down is empty, a check box shows its mixed mark, a value that is only shown reads **--**; a menu's **Offset:** is grey then, and **Default button:** is grey for menus whose buttons differ), the location of assets **<< ‹n› Assets >>**, and what is set in the sheet goes to all of them as one step of Undo (a click on a mixed check box turns it off for all; only a menu's **Still** of **Duration:** turns on for all, as Encore's Hold Forever does). A playlist's list is shown when the lists are the same; a title added there goes to the end of each. Slideshows show an empty audio list that takes nothing, and a timeline's or slideshow's subtitle colors only their **Color Set:** |
| The delete button | **Delete the selected item. Links to it become not set. An asset that is in use cannot be deleted.** |
| Deleting a timeline | Delete, its **Clear** or the delete button on a timeline (or on a folder with timelines in it) asks once first: **Delete the timeline “‹name›” from the project? The chapter playlists made from it are deleted too.**, or with more than one timeline **Delete the selected timelines from the project? The chapter playlists made from them are deleted too.** (**Yes** / **No**). **Yes** deletes everything chosen, and one Undo brings it back. **No** keeps the timelines and the folders they are in; the other chosen items are still deleted |
| Files dragged over the window | **Drop to import ‹n› items into the project** |
| A project (`.dcproj`) dragged over the window | **Drop to open this project** |
| **Same as Source Frame Rate** | In a video asset's right-click menu on an HD Blu-ray: the disc's Blu-ray video takes the video's frame rate at its size ([Matching the Disc's Frame Rate to a Video](05-assets.md#matching-the-discs-frame-rate-to-a-video)) |

## 26.2 Properties Panel

While the Properties panel is the one in use, the Edit menu has only **Undo**, **Redo**, **History** and **Preferences…**:
the rest is grey, and their keys (Delete, Ctrl+A, Ctrl+C and the others) do nothing there.

### Disc

| Item | What it does |
|---|---|
| **Name:** | **Also the volume label of the ISO image (letters and digits only)** |
| **Override:** of First Play | Disabled with **Set the first play to a timeline, slideshow or playlist, or to a menu that ends with one, first** until First Play plays something, or shows a menu whose end action plays something; as in Encore, beside such a menu while it stays (**Still** of **Duration:** on, or a motion menu's **Loop #:** **Infinite**) with **Let the menu end first: turn Still off in Duration:, or set a Loop # other than Infinite** ([10.1](10-navigation.md#101-first-play-and-title-button)) |
| **Last menu** of First Play and of its **Override:** | Grey in the list, the ▶ and **Specify Link…**, as in Encore, with **No menu has played yet when the disc starts, so there is no last menu to go back to**; a project that has it keeps it ([10.1](10-navigation.md#101-first-play-and-title-button)) |
| **Main Timeline:** | Below the Title Button: a timeline or a whole chapter playlist, the first timeline until another is set (a DVD's title 1, [10.1](10-navigation.md#101-first-play-and-title-button)) |
| **Set Audio:** / **Set Subtitle:** | **No Change** keeps what the player has; a number picks that track (subtitles also **Off**) |
| **Size:** | **BD25 (25 GB)**, **BD50 (50 GB)**, **BD100 (100 GB, BDXL 3 layers)**, **BD128 (128 GB, BDXL 4 layers)** on a Blu-ray; DVD5 and DVD9 on a DVD |

### Timeline

| Item | What it does |
|---|---|
| **Override:** | Disabled with **Set the end action to a timeline, slideshow or playlist first** until the end action plays something |
| **Pop-up Menu:** | **The Blu-ray pop-up menu the remote's Pop-up Menu button opens over this timeline (menus set as a Blu-ray pop-up menu)** |
| **Parental level:** of the title | Its own level over the disc's; without one it shows **Disc's (none)** or the disc's level ("Disc's (3)"). On a Blu-ray: **A Blu-ray player whose parental age is below the level's does not play the title (levels 1 to 8: all ages, 6, 10, 13, 15, 17, 18 and 21)**; on a DVD: **A player set to a lower level asks for its password before the title plays** |
| **Parental Alternative:** of the title | **What plays in the title's place on a player below its parental level (not set: it stops)**; disabled with **Set a parental level first** |
| The **DVD Transcode Status** reasons | Why an MPEG-2 video that is otherwise a DVD's is transcoded for one: **A GOP of ‹n› frames at ‹time›: a DVD takes up to ‹limit›** (the longest one that plays), **Another shape (4:3 or 16:9) than its timeline's: black bars keep it**, **The pictures change their size, shape, frame rate or scanning on the way** or **Trimmed inside a GOP: with its clips cut at GOPs, it would go on the DVD as it is** (the long GOP is trimmed off, but a clip was cut at some other frame while the video was transcoded for it). And of sound: **Its Dolby Digital changes from ‹form› to ‹form› at ‹time› of the file: it is converted into one form for the disc** (each form as **‹2.0› channels at ‹384› kbit/s and ‹48› kHz**; shown whatever the status says, also of an AC-3 file), on the **Blu-ray Transcode Status** on a Blu-ray |
| The **Blu-ray Transcode Status** reasons | Why a video is transcoded for a Blu-ray: **Not H.264 (nor HD MPEG-2 that fits the format)**, **SD video: only an SD Blu-ray in MPEG-2 takes it as it is**, **Not 4:2:0 at 8 bits (10-bit or 4:2:2)**, **Interlaced, and the Blu-ray video is progressive**, **Progressive, and the Blu-ray video is interlaced**, **H.264 profile ‹profile›: a Blu-ray takes Main or High**, **H.264 level ‹n›: a Blu-ray takes up to 4.1**, **‹width› x ‹height›: not the Blu-ray video's size**, **‹rate› fps: not the Blu-ray video's frame rate**, **‹rate› Mbps on average: a Blu-ray takes up to 40**, **Pictures are missing in the middle (lost packets or a pause)**, **A GOP of ‹n› frames at ‹time›: MPEG-2 on a Blu-ray takes up to ‹limit›** (the longest one in the file), **A buffer of ‹n› Mbit at ‹rate› Mbit/s: its level allows ‹limit› Mbit at ‹rate› Mbit/s** (what the video's headers ask a player for, more than the level they name allows), **A buffer of ‹n› Mbit at ‹rate› Mbit/s: more than a Blu-ray player has (‹limit› Mbit at ‹rate› Mbit/s), as graphics cards' exports often ask** (H.264 within its level asking for more than a Blu-ray player's 30 Mbit or 40 Mbit/s, as exports of graphics cards' encoders often do), **A decoder keeps ‹n› of its frames, more than the ‹limit› the stream says or its level allows, as graphics cards' exports that refer to B pictures do** (H.264 whose frames would be too many for a player at the disc's times), **Its pictures' messages say other times than they can be decoded at** (H.264 whose picture timing messages cannot be met, nor written anew), **The pictures start more than a minute after the sound, or at a place a disc cannot start at** (a recording cut without converting it, for example), **Shown turned (a phone held upright): turned as it is transcoded**, **Other colors than a Blu-ray video's (HDR, BT.2020, full range and so on): converted as it is transcoded**, **Shown mirrored (a phone's front camera): mirrored as it is transcoded** or **The pictures change their size, shape, frame rate or scanning on the way** (a broadcast that goes from 4:3 to 16:9, for example; said only of a video that would go on as it is otherwise: only such a video is looked through for it) |

### Chapter

| Item | What it does |
|---|---|
| **End Action:** / **Override:** of a chapter | Below a line under the poster frame: where the disc goes once the chapter has played, and after the title that plays; the Override is disabled with **Set the end action to a timeline, slideshow or playlist first** ([6.3](06-timelines.md#63-chapter-points)) |
| **Parental Alternative:** of a chapter | **The video a player set below the level plays in this chapter's place (a DVD parental block)** |
| **Parental level:** of a chapter | **Players set below this parental level play the alternative; players at it or above, and players with no level set, play the chapter**; disabled with **Choose an alternative video first** |

### Clips

| Item | What it does |
|---|---|
| **Video Clip**, **Still Clip**, **Audio Clip** | The sheet of a clip chosen in the Timeline Viewer, as Encore's: **Name:**, **Location:**, **Format:**, **Source In:** (where the clip starts in its file; not on a still clip), **Duration:**, **In point:** and **Out point:** (where it is on the timeline), **Original:** (the size of its file) and **Encoded:** (about what the clip takes on the disc, after **Refresh Usage** in the Build panel). Only a still clip's **Scale:** is set there (Encore's Video Clip has a closed-caption row too: DiscCraft makes no closed captions) |
| **Subtitle Clip** | Its **Text:**, **Duration:**, **In point:**, **Out point:** and **Highlight:**, and the look of its text ([11.2](11-subtitles.md#112-editing)) |
| Several clips of one kind chosen | One sheet for them all: a row they share shows its value; where they differ, the name and the text read **<< ‹n› Values >>**, the sizes **--** and the other rows are empty. What is set there (a subtitle clip's text, highlight and look, a still clip's scale) goes to each of them, as one step of **Edit ▸ Undo** |
| Clips of different kinds, or clips and chapter points | **Mixed Selection**: **Objects of different types are selected** |
| Several chapter points alone | Encore's **Chapter** sheet for them all: **Name:** (their shared name or **<< ‹n› Values >>**; a name typed there goes to each), **Chapter Number:** and **In:** empty, **Poster Frame:** (their shared one, or dashes), **End Action:** and **Override:** set for each. One step of **Edit ▸ Undo** |

### Menu, button and the other items

| Item | What it does |
|---|---|
| **Motion Buttons** | **Set menu buttons to motion buttons**; the video settings are on the **(Motion tab)** |
| **Override:** of a button's link | Disabled with **Set the link to a timeline, slideshow or playlist first** |
| A menu's **Override:** | Where the disc goes after the title the menu's end action plays. As in Encore, only while the menu ends: disabled with **Set the end action to a timeline, slideshow or playlist first**, and while it stays (**Still** of **Duration:** on, or a motion menu's **Loop #:** **Infinite**) with **Let the menu end first: turn Still off in Duration:, or set a Loop # other than Infinite**. An override set before stays shown and is built as before |
| A shape's colors | **Fill, stroke and anti-alias colors with their opacity** |
| A link to an item that is gone | **(missing)** |
| A button without text | **(unnamed)** |
| **Color Set:** of a timeline or a slideshow (its subtitles) | **Timeline Default** (the project's one set: its colors changed with it chosen change for every timeline and slideshow set to it), one of the project's named sets (shared the same way, as in Encore), or **Custom** (colors of its own, or a named set's taken in an earlier version) |
| **Composition:** of an EffectCraft project's asset | **Active in the Project** (the composition the project had open in EffectCraft), or one by its name |
| **Set as Blu-ray Pop-up Menu** (a menu's pop-up tab) | **A Blu-ray pop-up menu opens over the video of the timelines that choose it as their Pop-up Menu (in the timeline's properties). On a DVD, and when this is off, it is an ordinary menu.** Below it: **To see how the pop-up looks over the video, choose one of those timelines and a frame above (the viewer only).** |
| **Export Highlights in Rich Color** | **When enabled, rich color highlights are exported for Blu-ray as 256-color images.** |
| A menu's **Color Set:** | **Automatic**, **Menu Default** (the project's one set: changed for one menu, it changes for every menu set to it) or one of the project's named sets (made with **New…** or **Import…** in **Menu ▸ Edit Menu Color Set…**, and shared the same way, as in Encore). **Custom** shows a menu with a set of its own (one imported under a name the project has already, or a named set chosen in an earlier version). A file of an earlier version gives **Menu Default** the set most of its menus have; menus with other colors keep them as **Custom**. A pop-up menu has no **User Operations:** row, as in Encore |
| A menu's **Duration:** | A motion menu shows its video's length (**‹n› s (motion)**): **Without an end action the menu repeats (None: it stops on the last picture).** A still menu with a time: **Set an end action to leave the menu when the time is up.** |
| A button's **Transition:** | **Played after the button is activated, before its link.** |
| **Create Text Subpicture** of a button | The highlight takes the shape of the button's text (off: a frame) |
| Several buttons selected | **‹n› buttons selected**: a change goes to all of them |
| Buttons with texts, images or a PSD's layers in no set (the Direct Select Tool) | **Mixed Selection**: **Objects of different types are selected**, as in Encore |
| A subtitle's highlight group | **Track Setting (Group ‹n›)** uses its track's group; or a group of its own |
| A choice that cannot be used | Its tip: **Not available here.** |

### Slide and slideshow

| Item | What it does |
|---|---|
| **Transition:** of a slide | **Match slideshow setting** takes the slideshow's. The cut out of the slide to the next one, so grey on the last slide |
| Transition options (under a slide's own transition, and under the slideshow's) | Those its kind uses: **Direction:** (West to East, the diagonals and the others, eight), **Reverse** (played backwards), **Border width:** and **Border color:** (a band along the edge, in pixels), **Anti-aliasing:** (**Off** / **Low** / **Medium** / **High**), **Position:** with **X:** and **Y:** (where Zoom and Iris Round grow from, in pixels) ([7](07-slideshows.md#7-making-slideshows)) |
| **Manual advance** of a slide | **This slide holds until the viewer presses Next or Enter** |
| **Create Subtitle** | **Create a subtitle that matches the slide** |
| **Pan & Zoom** | **The picture moves slowly while the slide is up** |
| A slideshow's **Audio** | As in the Slideshow Viewer: the audio list, **Add audio…** with its pick whip, **Fit Slideshow to Audio Duration** and **Loop Audio** |
| **Scale:** | **Scale and Apply Matte** (the whole picture, bars around it), **Scale and Crop** (filling the screen, the edges cut), **Do Not Scale** |

### Playlist

| Item | What it does |
|---|---|
| The `▶` button | **Add an item or remove the selected one**: **Specify Link** ▸ an item adds it (a timeline opens onto its chapters, a chapter playlist onto the whole list and its items), **Delete** removes the selected one |
| **Remove** | **Remove the selected entry (or double-click it)** |
| Its end action and override | Disabled with **Add an item to the playlist first** |
| An empty playlist | **Drag timelines, slideshows or chapter playlists here, or use ▶.** |

### Asset

| Item | What it does |
|---|---|
| An asset's **Use Maximum Render Quality** / **Use Frame Blending** | Shown as set in **Transcode Settings**; the tip says **Changed in Transcode Settings…** |

## 26.3 Character Panel

| Item | What it does |
|---|---|
| With nothing chosen | **Nothing is selected: these are the characters of the next text typed**; **Reset**: **The next text typed gets the default characters** |
| **Color:** ▸ **Own color** | A part of the text keeps a color of its own instead of the text's |
| **Whole text** | **Set the size, color, font and style of the whole text instead** (shown while a part of a text is selected) |
| **Font:** | **Default font** is DiscCraft's own face; a font that is missing shows **(not on this computer)**: **The default font is used instead** |
| `B` / `I` | **Faux bold**, **Faux italic** (thickened or slanted by DiscCraft) |
| `TT` / `Tt` | **All caps**, **Small caps** |
| `⇤` / `↔` / `⇥` | **Align left**, **Align center**, **Align right** |
| **At a width** | **Paragraph text: the lines wrap at this width (a vertical text's columns at this height). Dragging with a text tool draws such a box** |
| **Box height** | **The lines past this height are not drawn (a vertical text: the columns past this width)** |
| **Leading:** | **How far apart the baselines of the lines are; Automatic: 120 % of the size**; a +/− px value beside it is **Extra leading from an older project: choosing a leading takes it away** |
| **Tsume:** | **Takes this much of the blank around Japanese characters out** (shown with **Show Asian Text Options**, as are the next two) |
| **Mojikumi:** | **None**, **Half-width punctuation**, **Half-width punctuation at line ends**, **Full-width punctuation at line ends** or **Full-width punctuation** |
| **Kinsoku:** | **Where the lines of a text that wraps at a width may not break**: **None**, **Weak kinsoku**, **Strong kinsoku** |
| The panel's menu (≡) | Below the Panel Menu's items, as in Encore: **Show Asian Text Options** (shows **Tsume:**, **Mojikumi:** and **Kinsoku:**; on at first in Japanese), **Push In First** / **Push Out First** / **Push Out Only** (**How a character that may not start a line is kept off it: taken into the line above, or the character before it taken down**) and **Burasagari** (**A full-width comma or full stop that does not fit hangs past the end of the line**), for what the panel shows |
| `aa` | **Anti-aliasing**: **None**, **Crisp**, **Strong** (edges a little heavier), **Smooth** (drawn as Crisp, as in Encore), **Sharp** (edges a little crisper) |
| **Characters:** | While a part of a text is selected: **‹n› to ‹n› (selected in the text)**, the characters a change goes to |

## 26.4 Library Panel

| Item | What it does |
|---|---|
| The eight icons at the top | **Toggle menu display**, **Toggle button display**, **Toggle image display**, **Toggle background display**, **Toggle layer set display**, **Toggle replacement layer display**, **Toggle text item display**, **Toggle shape display**: click one to show only that kind, Ctrl+click to add or remove it |
| **Set:** | **Select a library set**: **General** (DiscCraft's own), **User** (yours) and the sets you make |
| **Place** | **Place the selected item in the open menu** |
| **Replace** | **Replace the open menu with the selected menu, keeping its links** |
| **Set Background** | **Use the selected background in the open menu** |
| **New Menu** | **Create a new menu from the selected menu**; the right-click menu calls it **Create New Menu** |
| **Set as Default Menu** (right-click menu) | **New Menu makes this one while this set is shown, in projects of this television standard** ([9.1](09-menus.md#91-how-to-create-them)). The default has a star on its icon, and its tip is **Menu (default)** |
| **Create New Pop-up Menu** / **Create New Menu Page** (right-click menu) | The selected menu as a Blu-ray pop-up menu, or its buttons on a new page of the open menu ([9.1](09-menus.md#91-how-to-create-them)) |
| **Set as Default Button** (right-click menu) | **What is dragged onto a menu from the Project panel makes this one while this set is shown** ([9.1](09-menus.md#91-how-to-create-them)). Its tip is **Button (default)** |
| **Show in Explorer** (right-click menu) | The file of an item made from a file, or of a picture of the project |
| **Add Item** | **Save the open menu (or its selected button, text, image or shape) to the User set of the library** |
| **Delete Item** | **Remove the selected item from the library** (not a menu or button chosen as a default) |
| **Add Items from Files…** | **Copy files into the set shown: each is a menu, a button, a picture, a background, a layer set or a replacement layer by its contents**; the file dialog lists **Library Files** |
| **Import Folder…** | **Make a set of the folder chosen and of each folder under it that has PSDs or pictures** |
| **New Set…** / **Rename Set…** / **Delete Set** | A set of your own, which starts with a copy of the default menu and button of the set shown; when one is deleted **Its items move to the User set** |
| The tip of the eight icons | **Click: this kind only. Ctrl+click: add or remove it.** |
| The shapes of **General** | **Rectangle**, **Rounded Rectangle**, **Ellipse**; in the Layers panel a shape placed in a menu is named **Shape: ‹name›** (a picture **Image: ‹name›**) |

Right-clicking an item selects it, as clicking it does (as in Encore).

The **General** set holds these menus: **Blank Menu** (no buttons), **Plain Dark**, **Plain Light** (buttons Play, **Setup** and Quit), **Bottom
Bar**, **Chapter Grid**, **Thumbnail Grid**, **Chapter Pages**, **Scene Pages** (with previous and next buttons),
**Left List**, **Marquee** (Play Movie, **Chapters**, **Extras** and **Setup**), **Chapter Strip** (four chapter
thumbnails with previous, main menu and next buttons), **Language Selection** (**Audio** and **Subtitles** buttons
that start with no link: link each to the menu or title that sets that stream, and a main menu button); these
buttons: **Wide Button**, **Small Button**, **Tile**, **Video Thumbnail**, **Full-Width Bar**; and
these backgrounds: **Black**, **Charcoal**, **Navy**, **Forest**, **Wine**, **Ivory**. The chapter menus work as chapter
index templates ([8.3](08-playlists.md#83-chapter-index)).

## 26.5 Styles Panel

| Item | What it does |
|---|---|
| The three icons | **Toggle text style display**, **Toggle image style display**, **Toggle shape style display** |
| **Apply** | **Puts the style on the selected text, the text of the selected buttons, or the selected image or shape** |
| **New** | **Keeps the look of the selected text, button, image or shape as a style of the User set** |
| An empty set | **No styles yet: select a text, button, image or shape and choose New** |

## 26.6 Timeline Viewer

| Item | What it does |
|---|---|
| The settings button above the tracks | **Timeline Display Settings** (what the tracks show) |
| The marker button | **Add Chapter** (at the playhead; grey on a chapter point, in the first 0.4 seconds of the timeline, in its last 0.4 seconds and past its end, in the black left past the timeline's end by an edit ([6.1](06-timelines.md#61-creation)) and with 99 chapter points, as in Encore; 0.4 seconds or more from the other chapter points, [6.3](06-timelines.md#63-chapter-points)) |
| A track heading | Chooses the track (one audio and one subtitle track; the chosen heading is lighter) |
| A track heading's speaker | **Hear This Track in Monitor** (and chooses the track) |
| A subtitle track heading's eye | **Show Subtitles in Monitor** (and chooses the track) |
| A track heading's language list | The track's language, chosen in the open list. Closed, the list is not changed by the arrow keys, Home, End or the wheel (it keeps the keyboard after it was opened, until you click elsewhere); the wheel over it scrolls the tracks up and down |
| Right-click the ruler or a track | **Add Chapter Point Here** (grey on a chapter point, as in Encore, and where **Add Chapter** is grey); on a chapter marker **Delete Chapter Point** |
| The wheel over the ruler or the tracks | Scrolls the timeline sideways: forward in time (rolled down) or back (rolled up), as in Encore, and so do two fingers on a trackpad; Shift+wheel scrolls the tracks up and down (Encore has no wheel for that), as the plain wheel does over the track headings; Alt+wheel zooms about the pointer |
| Ctrl+wheel over the ruler or the tracks | The playhead a frame back (rolled up) or on (rolled down) a notch, and the Monitor with it |
| **Add Audio Clip Here** | The project's audio, or **(no audio assets)** when there is none |
| **Clear Video Clip** | Removes the clip and leaves its place empty |
| Right-click a subtitle clip | Encore's menu of a subtitle clip, and none of the timeline's items: **Cut** / **Copy** (keep it for Paste; Cut also removes it), **Paste** (the copy on this clip's track at the playhead), **Clear** (removes it from its track), **Ripple Delete** (also moves the subtitle clips after it on its track up), **Update Markers from Source (Replace All Markers)** (greyed out), **Add Subtitle Track…**, **Delete Subtitle Track**, **Import Subtitles ▸**, **Export Subtitles ▸** (as in the Timeline menu) and **Fix Gaps** (widens every gap of the track under 5 frames on a Blu-ray title that is not 720x480; greyed out when there is none: [11.2](11-subtitles.md#112-editing)) |
| Right-click a subtitle track where it has no clip | Encore's menu of the track (it chooses the track): **Paste**, **Add Subtitle Track…**, **Delete Subtitle Track**, **Import Subtitles ▸**, **Export Subtitles ▸** and **Fix Gaps** |
| The warning on a subtitle track heading | **Clips don't have safe gaps for BD export.**: two subtitles of the track are less than 5 frames apart on a Blu-ray title that needs the gaps; their edges are marked in red. A message after **Fix Gaps** says **Subtitle gaps were successfully fixed.**, or **Some gaps could not be fixed automatically. Those clips are of the minimum allowed duration. Fix them manually.** |
| Shift+click a clip | Adds it to the clips chosen, or takes a chosen one away (video, audio and subtitle clips together, as in Encore) |
| Shift+click a chapter point's flag | Adds the chapter point to what is chosen, or takes it away (as in Encore; **Edit ▸ Select All** chooses every chapter point too) |
| Click or drag from an empty place of the tracks | A click lets go of the clips chosen (the playhead stays: the ruler moves it). A drag draws a box that chooses the clips it touches; with Shift, it adds them or takes them away |
| **Select All in Track** | On a track heading's right-click (the video heading's only item), and a double-click on the heading's name: chooses every clip of the track and no other (greyed out on a track with no clip) |
| Drag one of several chosen clips, or an edge of one | Moves them all by as many frames (they stop together at the start of the timeline and at a clip that is not chosen, and snap to the edges on their tracks as in Encore; the chapter points chosen move with them, and a drag of a chosen flag moves the chapter points chosen alone), or trims that edge of each by as much. One **Edit ▸ Undo** each (**Move Clips**, **Trim Clips**) |
| Right-click one of several chosen clips | Encore's menu of clips, for all of them: **Cut** (removes them; greyed out for subtitle clips alone, as is **Copy**), **Copy** (keeps nothing to paste, as in Encore), **Paste** (greyed out), **Clear**, **Ripple Delete** (each track closes up on its own), **Update Markers from Source (Replace All Markers)** (greyed out) |
| **Ripple Delete** | **Removes the clip and moves the clips after it up into its place** |
| With no timeline | **No timeline selected** |

## 26.7 Monitor

As in Encore, while the Monitor is the panel in use the Edit menu has only **Undo**, **Redo**, **History** and
**Preferences…** (the rest is grey, and their keys do nothing there), and a right-click on it opens no menu.

| Item | What it does |
|---|---|
| The transport buttons | **Step Backward - Hold Alt for previous GOP**, **Play**, **Step Forward - Hold Alt for next GOP**: as in Encore, a click steps one frame (Left Arrow and Right Arrow do the same, Space plays and stops). With Alt held, as in Encore, the steps go to where the previous or the next GOP starts, in a clip whose MPEG-2 goes on the disc as it is or an MPEG-1 or MPEG-2 file that is converted for the disc, on into the clips after it and before it (back, a clip's start counts too); where there is none to go to (past the last GOP, past the video, in H.264 and other video, in a slideshow) the playhead stays. With Alt held they stop the playback, as in Encore (a step of a frame plays on from there) |
| The marker button | **Add Chapter** (grey for a slideshow, whose slides are its chapters; the subtitle buttons are not there either) |
| A subtitle on the picture | **Double-click to change the subtitle's text** |
| The frame of a selected subtitle | While its clip is selected and the Monitor shows it: **Drag to move the subtitle's frame. Double-click to change its text**; its eight handles **Resize the subtitle's frame** ([11.2](11-subtitles.md#112-editing)) |
| **Exit Preview** | Back to the editing view after **Open Build Output** |
| **Magnification** | **Fit** or a percentage (the Menu Viewer has the same list) |
| The time beside the buttons | The playhead's time (tip **Now**); **Stopped** with no timeline or slideshow |
| The speed | **Playback speed (J slower, L faster, K stop). The sound keeps its pitch up to 2×; faster playback is silent.** |
| A video whose picture cannot be decoded | **The picture cannot be shown: ‹reason›** and **Play to hear the sound.**, with **This disc carries the video as it is, without converting it.** or **This disc would have to convert the video, which it cannot do.** |
| The box of a subtitle being typed | **Type the subtitle** while it is empty |
| Previewing the built disc | **Not previewing. Build first, then choose Open Build Output.** until then; a part of the disc that is not a menu shows **This PGC is not a menu (hidden PGC).** |

## 26.8 Slideshow Viewer

| Item | What it does |
|---|---|
| **Slideshow Options** | The options of the whole slideshow, below its slides |
| **Manual advance** | **Each slide holds until the viewer presses Next or Enter (DVD)** |
| **Random Pan & Zoom** | **Apply a random pan and zoom effect to all slides** |
| **Fit Slideshow to Audio Duration** | Shows every slide for the same time, so that the slideshow ends with its audio. The slides' own durations do not count while it is on |
| **Loop Audio** | Plays the audio again from its start while the slides go on |
| Several slides | Ctrl+click adds a slide or takes it away, Shift+click chooses the slides from the first chosen to the last, **Edit ▸ Select All** (Ctrl+A) all of them and **Deselect All** (Shift+Ctrl+A) or a click off the tiles none. A click on one of them leaves them chosen. A drag, Delete and **Clear** take them all. They share the slide sheet in Properties, as rows of one kind in the Project panel do ([26.1](#261-project-panel)), but without **<< ‹n› Values >>**: a field they differ in is empty |
| **fx** at the bottom right of a tile | The slide pans and zooms (its **Pan & Zoom**, or **Random Pan & Zoom**) |
| A small half-filled square at the top right of a tile | The slide has its own transition (the slide's **Transition:**, or **Transition** in its right-click menu) |
| A line along the foot of a tile's picture | On a slide with its own transition or Pan & Zoom: whether the slideshow is rendered into the build's cache. Dashed red, not yet (screen readers: **Not rendered**); solid green, rendered (**Rendered**; after **File ▸ Render ▸ Slideshow** or a build). The line stands for the slide's Pan & Zoom and the transitions into and out of it; a change to the slideshow turns red again, a moment later, only the tiles of what it changes |
| A slide's right-click menu | For the chosen slides: **Transition** (**Match slideshow setting** or a transition; grey on the last slide alone), **Copy Attributes** (one slide with a transition of its own or Pan & Zoom on), **Paste Attributes**, **Clear**, **Edit Original** (one slide), **Include Subtitle Clip**, **Manual Advance** and **Preview from Here** ([7](07-slideshows.md#7-making-slideshows)) |
| Pictures dragged from the Project panel | A line marks the gap they go to; let go, they are slides there, chosen. Videos and sounds are left out |
| A slide whose picture is gone | **Image asset** |
| With the slideshow gone | **Slideshow not found** |

## 26.9 Chapter Playlist Viewer

| Item | What it does |
|---|---|
| **Chapter #** / **Entry #** | The headings of the timeline's chapters (left) and of the playlist's entries (right) |
| **Add →** | **Add the selected chapters to the playlist in chapter order (or double-click one). Shift+click picks a range, Ctrl+click one more, Ctrl+A every chapter** |
| **Remove** | **Remove the selected entry (or double-click it)** |
| An entry whose chapter is gone | **(missing chapter)** |
| With the playlist gone | **Chapter playlist not found** |

## 26.10 Viewer Tabs

A viewer with nothing open says **Choose a menu**, **Choose a timeline**, **Choose a slideshow** or **Choose a chapter
playlist**, and its tab's list shows **(No menu)**, **(No timeline)** or **(No slideshow)**. Dragging a viewer's tab
moves the panel (**Drag the tab to move the panel**).

## 26.11 Menu Viewer

| Item | What it does |
|---|---|
| The arrows under the canvas | **Show Previous Page**, **Show Next Page** of a menu with pages |
| The highlight buttons | **Show normal subpicture**, **Show selected subpicture highlight**, **Show activated subpicture highlight** |
| **New Guide…** | **Horizontal Guide** or **Vertical Guide**, at a **Position:** in pixels |
| A missing picture's name | **(missing)** |
| With the menu gone | **Menu not found** |
| The marks between the page arrows | Their tip: **Current page number: ‹n›** |
| **Magnification** | **Fit** or a percentage |
| The canvas | The menu, in the middle of the viewer while it is smaller than the viewer (at **Fit**, along the way it does not fill), as in Encore; the rest of the viewer, to its edges, is the ground around it (where a guide is grabbed, a marquee starts and a click chooses nothing) |

## 26.12 Build Panel

| Item | What it does |
|---|---|
| **Region Code** | **1 - United States, Canada**, **2 - Japan, Europe, South Africa, Middle East**, **3 - Southeast Asia, Korea, Hong Kong**, **4 - Australia, Mexico, Central and South America**, **5 - Russia, South Asia, Africa, North Korea**, **6 - China**, **7 - Reserved (undefined)**, **8 - Special venues such as aircraft** |
| The size list | **4.7 GB (DVD5)**, **8.5 GB (DVD9)**, **25 GB (BD25)**, **50 GB (BD50)**, **100 GB (BDXL, 3 layers)**, **128 GB (BDXL, 4 layers)** or **Custom**: **The disc's size, in gibibytes (1 GiB = 1,073,741,824 bytes)** |
| The Source field | Where the disc made before is: **The disc image (.iso) to build from** or **The folder holding VIDEO_TS or BDMV, or a drive**; **Source:** is **Current project**, **Disc image** or **Disc folder** |
| The usage bar's overhead | **What the disc adds to the video and sound: the headers of its packs and a navigation pack every half second** (a Blu-ray: **What the disc adds to the video and sound: the headers of its packets, its tables and its clock**); before an update **No usage information** |
| **Parental level:** | As the title's ([26.2](#262-properties-panel)): **A Blu-ray player whose parental age is below the level's does not play the disc (levels 1 to 8: all ages, 6, 10, 13, 15, 17, 18 and 21)**; on a DVD **A player set to a lower level asks for its password before the disc plays** |
| The problems | **No problems** when the check finds none |
| **Locate Transcoded File for DVD…** / **Locate Transcoded File for Blu-ray…** | Point an asset at a file transcoded elsewhere: the file dialogs **Transcoded Video for DVD** or **Transcoded Video for Blu-ray**, then **Its Sound (Cancel: None)**; **Revert to Original** goes back |
| **Stop** of the progress | **Stops the build; what is already transcoded is kept for the next build**; while a disc is written **Stops writing; a write-once disc stopped part way cannot be used again** |
| The Transcode Progress panel | **Nothing is being transcoded**; its **Stop**: **Stops the transcodes of the build or of Transcode Now; what is already transcoded is kept** |
| The Media panel | **No media is being read** |
| What each output makes | A folder: **Creates a disc folder (VIDEO_TS or BDMV) on the hard drive.** An image: **Creates an ISO disc image on the hard drive.** DDP: **Creates a DDP image on the hard drive for replication.** A disc: **Creates a disc to play in a ‹kind› player, a computer or a game console.** |
| The lowered bit rate (Disc Info) | After **Build Again to Fit**: **The bit rate DiscCraft chose for the video is lowered to take ‹size› off the disc, as a build came out larger than the disc.**; **Use the Usual Bit Rate** takes it back ([14.6](14-build.md#146-about-output)) |
| The usage line | **‹size› used. ‹size› free.**; its tip is the breakdown (**Video and sound ‹size›, menus ‹size›, subtitles ‹size›, multiplexing ‹size›, ROM content ‹size›, file system and navigation ‹size›**); beside it **‹size› used for multiplexing.** and **‹size› used for DVD-ROM content.** (or **‹size› used for BD-ROM content.**); with a layer break also **Layer 0 (up to the layer break): about ‹n› of ‹limit›. Layer 1: about ‹n›, at most as much as layer 0.** and **Room left: ‹size› on layer 0, ‹size› on layer 1.** |
| The progress | **Preparing…**, **Transcoding ‹name›** or **Transcoding ‹title›: ‹n›% (‹time›)** (a video encoded again for coming out over its bit rate, [16](16-bluray.md): **Transcoding ‹name› again to keep to its bit rate**, **Transcoding ‹title› again to keep to its bit rate: ‹n›% (‹time›)**), **Reading ‹name›…** (a Blu-ray Disc's H.264 that goes on the disc as it is, read for the messages that say its buffer, [23.5](23-troubleshooting.md#235-messages)), **Writing the disc image**, **Taking out the disc image's files**, with **Time left: about ‹time›**; after **Stop** **Cancelling…** (a disc: **Stopping…**). Its tip: **The window can be minimized: the taskbar button shows how far it is.** |
| The Media panel while it reads | **Reading ‹n› media files** and their names |
| The structure check (under **Simulate**) | **Checking the disc's structure…**, **Structure check: no problems** or **Structure check: ‹n› errors, ‹n› warnings** and the problems' lines ([14.6](14-build.md#146-about-output)). **Copy Report**: **Copies the check's report (in English, as disccraft-cli check-disc prints it), with each problem's object and numbers.** |
| The **Layer Break** group (a DVD) | **Used for a dual-layer disc (8.5 GB).** Without a set break: **The build breaks at the first cell boundary past the middle of the image.** A set break takes **A timecode, a frame number (45f) or milliseconds (1501.5ms)** or **Playhead** (**Set the break at the timeline's playhead**): **The build starts a cell (not a chapter) at this frame. Layer 0 must be at least as large as layer 1.** A timeline that is gone shows **(missing)**. After an image build: **Last built image: ‹name›**, **Layer break at sector ‹n› (‹way›): layer 0 ‹n› / layer 1 ‹n› sectors**, then **As set.**, **Not where it was set (frame ‹n›).** or **The break is not at the start of a cell.**; after a folder build: **A folder has no layer break: build an image to check it.** |

### Writing to a disc

| Item | What it does |
|---|---|
| **Run test before writing** | Disabled on Windows: **Windows' disc writing (IMAPI2) has no test mode: the disc is written at once** |
| **Verify the disc after writing** | **Reads the disc back and compares it with the image, sector by sector, before it comes out** |
| The steps | **Erasing the disc**, **Formatting the disc** (a BD-RE, for an image larger than Windows' format holds), writing, **Closing the disc**, **Verifying the disc** |
| **Next Disc** | Asks for the next blank disc when several copies are written |
| The end | **Disc written**, **Disc written and verified**, or **The disc could not be written** with the reason |
| The recorder's disc | **‹kind›, blank, ‹size› free**, **‹kind›, rewritable, with data on it**, **‹kind›, not blank**, **‹kind›: cannot be written**, **‹kind›: cannot be written (a disc already written and closed, or a pressed one)**, **‹kind›: a writing stopped on it before (its first layer is fixed), so it cannot be written**, **‹kind›: being written**, or **No disc** / **No recorder** |
| macOS and Linux | No writing there yet: under it, that and how a disc is made instead ([14.7](14-build.md#147-writing-to-a-disc)). **Build**'s tip says the same |
| Several copies | **Writing the disc (copy ‹n› of ‹n›)**, **Disc written. Insert the next blank disc.**, **Insert a blank disc for copy ‹n› of ‹n›.**; at the end **‹n› discs written and verified** or **‹n› discs written** |
| **Stop** while verifying | **Verify stopped: the disc is written and closed, but not verified** |
| When it fails | The messages and what to do: [Writing a Disc](23-troubleshooting.md#writing-a-disc) |

## 26.13 Project Preview

| Item | What it does |
|---|---|
| The window's title | **Project Preview**, **Project Preview (Blu-ray)** or **Project Preview (Full Screen)** |
| The screen icon | **Where the picture is shown**: **In This Window** or Full Screen on Display n (its size and place) |
| **Exit Here** | **Close the preview and open what it shows** |
| **Exit and Return** | **Close the preview and go back to where you were** |
| The status bar when it opens | **Project Preview**, or what the disc goes without: **Left off the disc, as nothing leads there and it would stop the build: ‹names›** |
| The third line of a motion menu | **Motion**, **Motion (not rendered)**, or **Rendering** and **Rendering ‹n›%** |
| **Render** | **A motion menu stands still here until it is rendered** |
| **Go to Chapter** | Asks for a number (**Enter a chapter number** when it is not one) |
| The remote's buttons | **Arrows and Enter of the remote** |
| **Magnification** | 100% or 50% |
| Full Screen on a display | **Shown full screen. Esc there brings it back into this window.** |
| What plays | Where the disc is; **Paused ‹time›**; **Stopped** or **Stopped. Press Play to start again.** when it has stopped |

## 26.14 Dialogs

| Dialog | Items |
|---|---|
| **New Project** | **Name and Location** (the name starts as **Untitled**; the **▾** beside the location, **Recent Folders**, is a menu of the folders used before, **No recent folders** at first); the summary lines **Audio: Dolby Digital (AC-3) 192 kbps stereo, 448 kbps 5.1 (AC-3 and WAV sources are kept)** and **Bitrate: automatic, to fit the disc (video up to 9.8 Mbps)**; Blu-ray sizes **BD100 (100 GB, BDXL 3 layers)** and **BD128 (128 GB, BDXL 4 layers)** |
| More of **New Project** | **You can change the authoring mode and TV standard later in the disc properties.** **Leave the location empty to choose where to save later.** The summary lines also say **Video: ‹codec›, ‹width› x ‹height›, ‹rate› fps (files that fit go on as they are)** (for 1080i: **Video: ‹codec›, ‹width› x ‹height›, ‹rate› fps, interlaced (files that fit go on as they are)**, the rate that of its frames), **Video: MPEG-2, ‹width› x ‹height›, ‹rate› fps, progressive**, **Bitrate: ‹target› Mbps on average, up to ‹rate› (more when the disc has room, less when it is short)** and **Standard definition: HD sources are converted down to SD.** |
| The start dialog | **No recent projects** until a project is opened; a recent project's **Remove from List** |
| **Transcode Settings** | **Don't Transcode**: **This video goes on the disc as it is: it is not transcoded**; **Automatic**: **The project's Blu-ray format and codec, at the rate that fits the disc**; the project's row: **The project's settings: its TV standard and Blu-ray format**; **New Preset** (**No presets yet** while there is none). Notes on presets that do not apply: **On an HD Blu-ray only SD video is made in SD (720x480 or 720x576)**, **HD titles are made on an HD Blu-ray (the project's Blu-ray video, Transcode Defaults…)**, **An SD Blu-ray's titles all take the project's codec (Transcode Defaults…)**, **A DVD preset is an SD Blu-ray's in MPEG-2 (Transcode Defaults…)**, **Film shown by 3:2 pulldown is a DVD's**, **The project's Blu-ray video is SD: an asset's own format is chosen on an HD Blu-ray (Transcode Defaults…)** |
| **Edit Quality Presets** | **Preset:** with the icons **New Preset** and **Delete**; **Name:**, **Disc:**, a Blu-ray preset's **Codec:** (**MPEG-2**, **H.264** or **MPEG-2 or H.264**): **The formats the preset is offered for. MPEG-2 or H.264: every format, the GOP and least rate MPEG-2's only**, **Frame Rate:**, **Field Order:** (**None (Progressive)**, **Upper**, **Lower** or **Automatic (based on source)**): **The order of the two fields of each frame. Automatic: an interlaced video's own, else DiscCraft's. Upper or Lower: a video whose fields come the other way round has them swapped, each line made of the two of the other field around it (a little softer). None: each frame one moment, an interlaced video's made whole**, **Encoding:**, **Minimum Bitrate:**: **The least rate the video keeps to: where it would take less (a still picture), it is filled up to it with zero bytes, which the rest of the video gives up. Auto: none** (a Blu-ray preset's: **The least rate the video keeps to: where it would take less (a still picture), it is filled up to it with zero bytes, which the rest of the video gives up. MPEG-2 only: the H.264 encoder keeps a target and a peak. Auto: none**), **Bitrate:**, **Audio:** (a DVD preset's); the GOP: **M Frames:** (a DVD preset's **2** to **8**, a Blu-ray preset's **2** or **3**): **The distance between consecutive I and P frames.** and **N Frames:** (with an M of 4 to 8 a list, two buttons or the number alone, as Encore's): **The distance between consecutive I frames, a multiple of M field. A DVD takes 18 at most (15 for PAL, 14 for film): a longer one is made that long. Automatic: the longest, 12 for film** (a Blu-ray preset's: **The distance between consecutive I frames, a multiple of M field. A Blu-ray takes a second of them at most (two of H.264 whose peak is 15 Mbps or less): a longer one is made that long. Automatic: a second (MPEG-2 a little less)**); **Audio Bitrate:**: **Automatic: by the channels, 192 kbit/s for stereo and 448 kbit/s for 5.1** ([Quality Presets](05-assets.md#quality-presets)) |
| A quality preset | **Peak**: **The highest rate a moment of the video may take**; **Quality**: **How hard the encoder looks for movement, 1 to 5: lower is faster, and the picture is a little worse at the same bit rate**; **Use Maximum Render Quality**: **Scales with a sharp filter (Lanczos): fine detail does not shimmer when made smaller and stays crisp when made larger. Slower**; **Use Frame Blending**: **When the disc's frame rate differs from the video's, a picture that falls between two frames mixes them instead of repeating one** |
| A quality preset's **Encoding** | **VBR, 1 Pass**, **VBR, 2 Pass** or **CBR, 1 Pass** ([Quality Presets](05-assets.md#quality-presets)); **Edit Quality Presets**: **Named video bit rates and encodings, offered in Transcode Settings. They are kept with DiscCraft's settings, for every project.** |
| **Set Timeline User Operations…** (and a menu's) | The operations a player may be kept from: **Play or search by time**, **Play or search by chapter**, **Go up**, **Time or chapter search in the title**, **Subtitle menu**, **Audio menu**, **Angle menu**, **Select and activate buttons**, **Leave a still**, **Change audio**, **Change subtitles**, **Change angle**, **Change karaoke mix**, **Change display mode** and the others; **Allow All** clears them; the Properties panel shows **All allowed** when none is kept |
| **User Operations** | **Checked operations are allowed. Uncheck the ones the viewer may not use (DVD).** All of them: **Play or search by time**, **Play or search by chapter**, **Play a title**, **Stop**, **Go up**, **Time or chapter search in the title**, **Previous Chapter**, **Next Chapter**, **Fast forward**, **Rewind**, **Title button**, **Menu button**, **Subtitle menu**, **Audio menu**, **Angle menu**, **Chapter menu**, **Resume**, **Select and activate buttons**, **Leave a still**, **Pause**, **Change audio**, **Change subtitles**, **Change angle**, **Change karaoke mix**, **Change display mode**. The Properties panel shows **All allowed** or **‹n› prohibited** |
| **Create Disc Label** | **Printable area:** **Wide printable (22 to 118 mm)** or **Standard printable (43 to 118 mm)**; the label's layers **Picture** and **Guides (hidden, not printed)**; **Link a Disc Label** picks a label made elsewhere (**Disc label** files or **All files**); the chapter list is disabled with **No chapter has a name of its own**; a label opens in DesignCraft or in **the default app** |
| More of **Create Disc Label** | **Makes the disc's face at its real size in DesignCraft, to print on a printable disc on the printer's disc tray.** (or **DesignCraft was not found: makes the disc's face at its real size for PhotoCraft instead, to print on a printable disc on the printer's disc tray.**); **Found beside the project: ‹name›**; **The label made is linked to the project and kept when the project is saved (an earlier label's file stays where it is).**; the disc's sizes: **As the disc's package says; set the printer's disc settings the same.**; **The chapter names (‹n›)** |
| **Import from Blu-ray** | It starts with **Import from Blu-ray: choose the disc's drive or folder**; **Show playlists shorter than a minute**; a playlist whose clips are not there shows **Clip files are missing**, and one of HEVC video (an Ultra HD Blu-ray's, not imported) **HEVC video (Ultra HD Blu-ray) is not imported**; in the sound column, a format that is not read (such as DTS-HD LBR) shows as **‹sound› (not read)**, and Dolby TrueHD, which is read for the Dolby Digital it carries, as **‹sound› (its Dolby Digital)** |
| More of **Import from Blu-ray** | **Make the disc's menu a menu too**: **The first menu the disc shows becomes a menu with a button for each of its buttons that plays something, at the same place, linked to the timelines of what it plays. A draft to arrange further.** **Also what it plays before the menu (warnings, logos)** (with the menu): **What the disc plays before its menu comes in too, as timelines that it plays first, one after another, and then the menu. What the disc prohibits while they play (skipping a warning) is prohibited on them too: Timeline ▸ Set Timeline User Operations… changes that.** Below: **The playlist's clips are laid out in order with its chapters, the sound DiscCraft reads (LPCM, AC-3) and its subtitles (PG). Encrypted discs cannot be read; a disc image is read once it is mounted as a drive.** |
| **Image Script…** / **FAB Image Script…** | **Folder of the Pictures**; the color picks **Background** and **Fill / Color 1**; the position **Absolute** |
| **Map Colors** (after an image script is chosen) | **Click the picture to pick the color of the chosen item.** **Any other color in the pictures takes the nearest of the three.** The script: **‹file›: ‹n› subtitles**, and **‹n› pictures are not found, such as ‹path›** or **‹n› subtitles start before the one before them ends, such as ‹path›** with **OK leaves them out.**; an offset that cannot be read: **The offset is not a timecode.**; at the end **Read ‹n› subtitles** |
| **Link** (Ctrl+L) | Its heading says what it sets: **Link of the button**, **End Action** or **This link**. For the link of a button, an End Action, an Override, the First Play, the Title Button, a Remote Menu or a playlist's new item, **Audio:** / **Subtitle:** show below it too |
| **Link** of several buttons | Its heading: **Link of ‹n› buttons** |
| The **Metadata** panel | **Reload**: **Reads the file's metadata again**; the keywords: **Separate several with ;** |
| More of the **Metadata** panel | The rating: **None**, **Rejected**, ☆, ★ to ★★★★★; a file whose metadata is beside it says **From the sidecar file ‹name›** |
| **Playlist Name** | The name of a new playlist, **Untitled Playlist** at first (**Untitled Playlist 2** and so on when a playlist has that name) |
| The name of a new playlist | The **Playlist Name** dialog asks **Enter a name for the playlist:** |
| **New Color Set** | **New…** of a timeline's or slideshow's color set (Properties and **Timeline ▸ Edit Timeline Color Set…**) and of **Menu ▸ Edit Menu Color Set…** asks **New color set name:**, at first **Copy of** the set shown; a name a set in the list has already: **The color set name you have entered is already in use.** |
| **Import FilmCraft Markers…** | **All markers** or **Chapter markers only** |
| The sequences of **Import FilmCraft Markers…** | **‹name› (‹n› chapter markers, ‹n› markers)** |
| **Interpret Footage…** | The asset's own pixel aspect ratio is named as Encore names it: **Square Pixels (1.0)**, **SD NTSC (0.9091)**, **SD NTSC Widescreen (1.2121)**, **SD PAL (1.0940)** or **SD PAL Widescreen (1.4587)** (the SD names by the project's standard) |
| More of **Interpret Footage…** | A file whose own pixel aspect cannot be read: **Unknown** |
| **System Compatibility Report…** | **Operating system**, **CPU** (with **— 4 or more are recommended for converting video** under four threads), **System language**, **Settings folder**, **Log folder**, **Cache of Craft documents**, **DVD output** (**VIDEO_TS folder / ISO: MPEG-2, AC-3, LPCM, DTS (as it is), subpictures**), **Blu-ray output** (**BDMV folder / ISO: MPEG-2 (SD), H.264 1080p / 720p, AC-3, LPCM, PG subtitles, IG menus**); a version built from source says **development build** |
| More of **System Compatibility Report** | **CPU** says **‹n› hardware threads**; **Copy**: **Copies the report, to paste into a problem report.** |
| **Recover Unsaved Work** | A project never saved is listed as **Untitled project** |
| The file dialogs | The filters **DiscCraft project**, **Video files**, **Image files**, **Menu files**, **Library Files**, **All files** |
| **About DiscCraft** | **DVD and Blu-ray authoring.** **Version ‹version›**, **License: ‹license›** |
| **Add Chapter Points at Interval** | **Chapter points are added at every interval from the start.** **‹n› chapter points will be added.** |
| Ctrl+Shift held as DiscCraft starts | **Ctrl and Shift were held down as DiscCraft started.** **Reset the preferences to their defaults?** **Don't Reset** (the default, and Enter, Esc or closing it) starts with the preferences as they were; **Reset** puts them back ([18. Preferences](18-preferences.md#18-preferences)) |
| Closing or opening with unsaved changes | **Save changes to ‹name›?**: **Yes** saves, **No** does not, **Cancel** stays |
| Saving over another program's save | **Another program saved ‹name› after DiscCraft opened it.** **Replace File puts the project in this window over that save, and its changes are lost. Save As… keeps both.** **Save As…** (the default, and Enter) saves where the Save dialog says; **Replace File** saves over it; **Cancel** (and Esc) saves nothing, and a close, an exit, another project or a build that waited for the save does not happen (after **Save As…** or **Replace File** they go on) ([2.3](02-getting-started.md#23-saving)) |
| **Build Progress** at the end of a build | **The build is done.**, the place, **Titles ‹n› / chapters ‹n› / ‹size›**, **Elapsed: ‹time›**, what was left off and, under **The disc was made, but a player may not play it right here:**, what the build found that a player may not have in time ([12.1](12-check.md#121-problems-and-what-to-do)), that the disc is larger than the one chosen (**The disc was made, but does not fit on the disc chosen: …**, [12.1](12-check.md#121-problems-and-what-to-do)), that video was not converted again to keep to its bit rate for want of room (**The video of ‹names› came out over its bit rate …**, [12.1](12-check.md#121-problems-and-what-to-do)), and a disc of the other kind made before that the folder still holds (**‹folder› also holds a Blu-ray made before (‹BDMV, CERTIFICATE›): …**, [14.6](14-build.md#146-about-output)); **Open Folder** shows the disc in the file manager, **OK** closes. When a lower bit rate makes a disc that is too large fit, **DiscCraft can lower the bit rate it chose for the video from ‹rate› to ‹rate› and build the disc again so that it fits. The disc made now is replaced once the video has been converted again: if that build is stopped or fails before then, this one stays.** (without the rates when they are not known: **DiscCraft can lower the bit rate it chose for the video and build the disc again so that it fits. The disc made now is replaced once the video has been converted again: if that build is stopped or fails before then, this one stays.**) and **Build Again to Fit**, which builds it again at that rate ([14.6](14-build.md#146-about-output)). After writing a disc, what the status bar says |
| **Build Failed** | **The build stopped with this error. What was already transcoded stays for the next build.** and the error; **Copy** copies it, **OK** closes. For the usual causes it also says what to do: [23.5](23-troubleshooting.md#235-messages). Of a DVD image larger than two layers, where a lower bit rate makes the disc fit: **DiscCraft can lower the bit rate it chose for the video from ‹rate› to ‹rate› and build the disc again so that it fits.** (without the rates when they are not known: **DiscCraft can lower the bit rate it chose for the video and build the disc again so that it fits.**) and **Build Again to Fit**, which builds it again at that rate ([14.6](14-build.md#146-about-output)) |
| **Non-DVD Feature Warning** | A DVD build of a project with a menu set as a Blu-ray pop-up menu, after the check before the build, as in Encore: **Some features of this project are not supported on DVD, so the DVD is built without them: a menu set as a Blu-ray pop-up menu becomes an ordinary menu, and no title opens it over itself.** **OK** builds, **Cancel** starts no build. With **Don't show again** ticked, the dialog no longer shows, however it is closed (**OK**, **Cancel** or Esc), as in Encore (**Reset Warning Dialogs…** in **Preferences ▸ General** shows it again) |
| **Too Many Buttons** | A PSD with more than 36 buttons on a page imported into a DVD project, or put in the place of a menu, as in Encore: **“‹name›” has ‹n› buttons.** for each menu (after the sixth, **and ‹n› more**) and **A menu on a DVD has at most ‹most›. The others stay in its picture, but cannot be chosen on the disc.** The menu is made with all of them. With **Don't show again** ticked, **OK** closes it for good (until **Reset Warning Dialogs…** in **Preferences ▸ General**) |
| **Shorter File** | A shorter file shown with **Replace Asset…** for a video or a sound on a timeline: **The new file is shorter than the one it replaces. Its clips stay where they were, and black and silence play where the file ends.**, then for each timeline (after the sixth, **and ‹n› more**) **Chapters now on the black in “‹name›”: ‹count›** and **Clips of “‹name›” with nothing left to play: ‹count›**, with **Move those chapters if they are to start on a picture.** and **A clip with nothing left to play stops the build: choose Edit ▸ Undo, or put another file in its place.** when they apply; a timeline is named only when it has such chapters or clips. **OK** closes it ([Editing and Replacing](05-assets.md#editing-and-replacing)) |
| **Not Enough Free Space** | **The build needs about ‹size›, and there is ‹size› free where it writes (‹folder›). It would stop when the drive is full.** **Cancel** starts no build; **Ignore and Continue** builds all the same (the need is an estimate) |
| **Project Not Opened** | Why a project could not be opened (from **File ▸ Open Project…**, the recent projects, a dropped file or the command line): [23.5](23-troubleshooting.md#235-messages). The project that was open stays; **OK** closes |
| **Project Not Saved** | Why the project could not be saved, and what to do: a read-only file, a folder that is gone, a file another program holds, a write-protected folder, a full drive ([23.5](23-troubleshooting.md#235-messages)). **The changes are still in the window. File ▸ Save As… saves them under another name or in another folder.** |
| **Files Not Beside the Project** | **The project is saved, but files made for it could not be put beside it. They are still in the temporary folder, which the system may empty: ‹names›**: subtitles or sound taken out of a disc or video, or pictures and PSDs, from before the first save. **Make room on the drive, or allow writing in the project's folder, and save again.** |
| **File ▸ Import ▸ Menu…** and the others | The file dialogs **Import as Menu**, **Import as Pop-up Menu**, **Import as Menu Page** |
| **Add Audio Track** / **Add Subtitle Track** with nothing to add | **Import an audio file or a video with sound first.** / **Import a subtitle file (.srt) first.** |
| An empty submenu | **(none)** |

## 26.15 Pick Whips

The small circle beside a link field or an asset field:

- A link field's: **Drag onto an item in the Project panel, a box in the Flowchart, a button in the Menu Viewer or a
  chapter marker to link it**
- An asset field's: **Drag onto an asset in the Project panel to use it**

## 26.16 Layers Panel

A layer's lock is **locked** or **unlocked** (as a screen reader reads it); click the lock to change it.
On a menu made from a PSD, the eye of a PSD layer that is no button set, page or highlight in a set shows or hides it
on that menu ([9](09-menus.md#menu-pages)); the status bar then says **Layer hidden** or **Layer shown**. A button
set's eye is darker and changes nothing (a button hidden by it in an earlier version shows again when it is clicked).
On such a menu, a PSD layer's or group's lock (not a highlight's in a set) is the one Photoshop gave it, or the one
clicked here: a click unlocks it or locks it on that menu ([9](09-menus.md#menu-pages)), and the status bar says
**Layer unlocked** or **Layer locked**. A locked row, and a row in a locked group, chooses nothing (a button set and
the rows in it are locked by the set's own lock only, as in Encore).
The eye and the lock of a row are its **hidden** and **locked** marks for a screen reader, and a row says them after its
name. A row takes the keyboard as a click: Enter or Space selects it, ← closes a button's set and → opens it, ↑ / ↓
select the row above / below, and Shift with them selects the button sets from the one selected last.

## 26.17 Preferences

The tips and notes of Preferences ([18](18-preferences.md#18-preferences)).

| Preference | Its tip or note |
|---|---|
| **Default TV standard:** | **Used as the TV standard of new projects.** |
| **Playback quality:** | **How large the Monitor plays a title's pictures: High at full size, Draft at half, Automatic at half only for HD larger than 1280 × 720.** |
| **Reset Warning Dialogs…** | **Shows again the warnings turned off with Don't show again.** Grey while none is turned off |
| **Reset Warning Dialogs** (**Reset Warning Dialogs…**) | **The warnings ticked below, turned off with Don't show again, are shown again the next time they apply.** Below it, each warning turned off, ticked, by the title of its dialog (**Non-DVD Feature Warning**, **Too Many Buttons**, **Edit Still Duration**), as in Encore. **OK** shows again those left ticked, **Cancel** none |
| **Autosave:** | **Keeps a copy of a project with unsaved changes. If DiscCraft ends unexpectedly, the next start offers to recover it.** |
| **Check for updates at startup** | **Asks GitHub for a newer release each time DiscCraft starts. Off: DiscCraft asks only when you choose Help ▸ Check for Updates….** |
| **Still duration:** | **The slide duration of new slideshows, and the length of a picture put on a timeline.** |
| **Subtitle duration:** | **The length of a subtitle added in the Monitor.** |
| **Audio language:** / **Subtitle language:** (Timelines) | **The language of new tracks (a code such as ja or en). Empty uses the disc's audio language.** |
| **Snap subtitle clips:** | **Disabled** or **Enabled**. **A subtitle clip moved in a timeline snaps to the clips before and after it on its track: its start to the end of the one before, its end to the start of the one after.** |
| **Audio Device:** (Video Out) | **Where playback in the Monitor and the previews sounds, from the next time it starts. A device that is no longer there gives way to the system's default.** |
| **Audio Hardware Settings** (**Audio Output Device…**) | **Where playback in the Monitor and the previews sounds, from the next time it starts. A larger buffer plays more smoothly on a busy computer and starts the playback later: the picture waits for the sound.** While the buffer is the device's: **The device's own** |
| **Video Device:** | **The picture of the title the Monitor or a preview plays, shown full screen on another display or in a window of its own. Esc in that window turns it off.** The displays: **Display ‹n›: ‹width› x ‹height›**, or **Display ‹n› (not connected)** |
| **Media Cache Database ▸ Clean** | **Forgets the lengths, sizes and thumbnails remembered of media files; they are read again when needed**; afterwards **Media cache cleaned: ‹n› files** |
| **Transcodes at a time:** | **A build and Transcode Now convert several titles at once, as many as the processor and the free memory take. Each takes memory of its own: choose fewer to leave more for other applications.** |
| **Use the hardware encoder for HD H.264** | **‹name›: the Blu-ray's 1080p and 720p H.264, several times as fast. Interlaced H.264 (1080i, standard definition) too, when the graphics card can encode fields. MPEG-2 stays on the processor, as does a video the encoder fails on.**; on a Windows without Media Foundation, such as an N edition without its Media Feature Pack, with an NVIDIA graphics card whose encoder works through NVIDIA's own interface, **NVIDIA NVENC, as Windows has no Media Foundation: the Blu-ray's 1080p and 720p H.264 of video in H.264 or HEVC (MP4, MOV and MKV files, transport streams), which the graphics card decodes too, and interlaced H.264 (1080i, standard definition) of any video. Other video stays on the processor, as do MPEG-2 and a video the graphics card fails on. On an N edition of Windows, its Media Feature Pack lets the encoder take other video too.**, or when the card does not encode fields **NVIDIA NVENC, as Windows has no Media Foundation: the Blu-ray's 1080p and 720p H.264 of video in H.264 or HEVC (MP4, MOV and MKV files, transport streams), which the graphics card decodes too. Other video stays on the processor, as do interlaced H.264 (this graphics card does not encode fields), MPEG-2 and a video the graphics card fails on. On an N edition of Windows, its Media Feature Pack lets the encoder take other video too.**; on such a Windows without that card **No hardware H.264 encoder can be used: Windows has no Media Foundation. On an N edition of Windows, add its Media Feature Pack.**; without any hardware encoder **No hardware H.264 encoder was found.** (the check box cannot be chosen then, tip: **This computer has no hardware H.264 encoder**) |
| **Hardware encoding:** | **How the hardware encoder weighs speed against picture quality. On NVIDIA's encoder Balanced is about 1.4 times as fast as Best Quality with the same pictures; other makers' encoders weigh it their own way.** |
| **Use the graphics card to scale and convert pictures** | **Pictures that cannot be passed on as they are (RGB sources, stills, a DVD's pictures) are scaled and converted on the graphics card, filtered much as Use Maximum Render Quality does. Faster mainly when small pictures are enlarged for a Blu-ray. Without a graphics card the processor does it.** |
| **Player region code:** / **Player parental level:** (Preview) | **The player the previews stand for. A disc that is not for its region, or whose parental level is above the player's, does not play.** |
| **Button Routing** (Menus) | **Saved with this project, so every computer builds the same routes.** |

## 26.18 Workspaces

| Item | What it does |
|---|---|
| **Window ▸ Workspace ▸ Reset “‹name›”** | Puts the panels back: a workspace of your own as it was saved, a built-in one as it starts |
| **New Workspace…** | Saves the panels as a workspace; a name already used shows **A workspace with this name is replaced.** |
| **Delete Workspace** | A workspace of your own; with none it lists **(none)** |

## 26.19 Flowchart

As in Encore, while the Flowchart is the panel in use the Edit menu has only **Undo**, **Redo**, **History** and
**Preferences…** (the rest is grey, and their keys, Delete and Ctrl+D among them, do nothing there).

| Item | What it does |
|---|---|
| **Link list** | A fold under the Flowchart that lists the links as text: each menu (**Menu: ‹name›**) with its buttons' links, and each title's end (**Timeline: ‹name› → end action: ‹target›**) |
