# 4. The Screen

[Contents](README.md) · Previous: [3. Making Your First DVD](03-tutorial.md#3-making-your-first-dvd) · Next: [5. Importing Assets](05-assets.md#5-importing-assets)

> **In this chapter**
>
> - Learn the names and roles of each part of the screen (menu bar, Tools panel, panels)
> - Change the panel layout and save it as a workspace

Below the menu bar is the Tools panel, a strip with the tools. At the very bottom is the status bar. The space between
them is filled by panels (docked tab groups). The status bar shows the result of the previous operation and the progress during a build (a
DiscCraft-only feature not found in Encore).

![Screen layout: 1 Menu Bar, 2 Tools Panel, 3 Project / Menus / Timelines / Build Panels, 4 Monitor / Menu Viewer / Flowchart, 5 Properties / Disc etc., 6 Library / Layers, 7 Timeline Viewer / Slideshow Viewer, 8 Status Bar](../images/en/screen/window-parts.png)

## 4.1 Menu Bar

There are 8 menus: **File / Edit / Object / Menu / Timeline / View / Window / Help**. Items and shortcuts follow
Encore's defaults by default. Commonly used items:

- **File ▸ New ▸** (Project / Menu / Timeline / Slideshow / Playlist / Chapter Playlist)
- **File ▸ Import ▸** (Asset… / Menu… / Pop-up Menu… / Menu Page… / Timeline… / Blu-ray… / Slideshow…)
- **File ▸ Preview / Check Project… / Build ▸ Folder… / Image…**
- **Edit ▸ Preferences…**, **Edit ▸ History ▸** (rewind multiple operations from the list of undoable actions)
- **Object ▸** (Convert to Button / Convert to Replacement Layer / Convert to Object, Create Subpicture, Thread Text into New Frame / Remove Text Threading, Specify Link…,
  Drop Shadow…, Flip, Rotate, Arrange, Align, Distribute; grey with a panel other than the Menu Viewer or the Layers
  panel in use, as in Encore: click the Menu Viewer to use them, [9.2](09-menus.md#92-buttons))
- **Menu ▸** (New Menu, Create Chapter Index, Replace Menu…, Add New Page, Edit Menu Color Set…, Set User Operations…, Save
  Menu as File…, Save Menu as Template…, Set End Action…)
- **Timeline ▸** (New Timeline / New Slideshow / New Chapter Playlist, add and remove tracks, import and export
  subtitles, add chapter points)
- **View ▸** (Zoom, the menu alone or with one of its three subpictures, Safe Areas, Button Routing, Guides, Chapter Names)
- **Window ▸** (Workspace, show/hide panels, the Tools panel too)
- **Help ▸** (Join the ArtCraft Discord… / ArtCraft Website / DiscCraft on GitHub / Report an Issue… / DiscCraft Help…
  (F1) / Reveal Log Files… / System Compatibility Report… / Check for Updates… / About DiscCraft). **DiscCraft Help…**
  opens this manual.

## 4.2 Tools Panel

Menu editing tools are on the left, and workspace selection is on the far right.

| Tool | Key |
|---|---|
| Selection Tool | V |
| Direct Select Tool | A |
| Move Tool | M |
| Rotate Tool | R |
| Text Tool | T |
| Vertical Text Tool | Y |
| Zoom Tool | Z |

To the right of these are the **Edit Menu in PhotoCraft** (Shift+Ctrl+M) and **Preview** (Alt+Ctrl+Space) buttons. The
selected tool has a pressed-in appearance. Tools under the mouse cursor are outlined, and their icons turn gold.

As in Encore, the tools are a panel (**Window ▸ Tools**, Ctrl+F4), at first a strip along the top that has no tab.
Drag the dots at its left end to move it: dropped on a group, it becomes a tab there (**Tools**), with the tools above
the **Workspace:** list; dropped on the top edge of the window, it is a strip again. **Window ▸ Tools** closes it and
opens it where it was.

## 4.3 Panels

By default, panels are arranged as follows.

| Location | Tabs |
|---|---|
| Left | Project / Menus / Timelines / Build |
| Center | Monitor / Menu Viewer / Flowchart |
| Top Right | Properties / Disc / Character / Metadata / Progress |
| Bottom Right | Library / Layers |
| Bottom | Timeline Viewer / Slideshow Viewer |

- **Project**: A list of all items (assets, timelines, menus, slideshows, playlists, chapter playlists, folders).
  Columns can be sorted, shown/hidden, and resized. **Move to Folder** moves an item into a folder or to the **Project root** (no folder); its rows that would move
  nothing are grey: where the item is already (the row with the check mark). A chapter playlist goes into a folder
  too, as in Encore.
  A click chooses a folder; a double-click, Enter or a click on its triangle opens or closes it, and **Edit ▸ Rename**
  renames the chosen one. **File ▸ New ▸ Folder…** asks for the new folder's name first (**New Folder Name**, with
  **Untitled Folder** chosen, or **Untitled Folder 2** and so on when a folder there has that name; **Cancel** makes none). A new folder goes beside the chosen item or inside the chosen
  folder, and so does a new menu, timeline or imported asset. As in Encore, folders are sorted with the other items by
  the sorted column. Names and other text sort in Encore's order (without regard to case or accents: signs, digits,
  letters, kana, kanji; [7](07-slideshows.md#7-making-slideshows)). Ctrl+click and Shift+click choose several rows; a drag moves them into a folder, onto an
  item's row into that item's folder, or onto the empty part of the panel to the top ([26.1](26-screen-reference.md#261-project-panel)).
  Right-click options include Open / Rename… / Set as First Play /
  Replace Asset… / Show in Explorer / Delete, etc. As in Encore, a click on an item chooses it and the viewers stay as they are
  (a right-click and the arrow keys too); a double-click, Enter or **Open** opens it in its viewer, a timeline and a slideshow
  with the Monitor in front. A double-click and Enter put you to work in the timeline's or the slideshow's viewer, with the
  keyboard there; Properties shows a timeline's chapter whose marker is chosen in the Timeline Viewer, or the timeline when
  none is, as in Encore.
- **Menus**: A list of menus and a list of buttons for the selected menu. Right-clicking a menu offers Set as First Play
  / Copy / Clear / Rename… / Edit Menu in PhotoCraft / Open / Preview from Here. Right-clicking a button offers Clear /
  Open in Menu Viewer / Open Link / Preview from Here (from the menu containing that button). A click on a menu chooses
  it (the viewers stay as they are); a double-click or **Open** opens it in the Menu Viewer.
- **Timelines**: A list of timelines and, below it, the chapters of the selected timeline (number, name, timeline,
  chapter in, poster). A click on a chapter's row chooses the chapter, its sheet in Properties, and leaves the viewers, the
  chapter point chosen in the Timeline Viewer and its playhead as they are; a double-click on it or its **Open** brings the
  Monitor forward with the Timeline Viewer, its playhead on the chapter and that chapter point chosen, and puts you to
  work there, as in Encore. Right-clicking a
  timeline offers Set as First Play / Copy / Clear / Rename… / Open / Preview from Here. Right-clicking a chapter offers
  Clear / Open / Preview from Here (the title starting from that chapter). The first chapter cannot be deleted. A click
  on a timeline chooses it (the viewers stay as they are); a double-click or **Open** opens it in the Timeline Viewer
  with the Monitor in front, as in Encore.
- **Build**: [Build Panel](14-build.md#14-building)
- **Monitor**: Playback of the built disc and preview of timelines and [slideshows](07-slideshows.md#7-making-slideshows)
  (of the viewer in front).

  > **Details**
  >
  > - The buttons on the bottom control bar follow Encore's layout: Zoom and Safe Area buttons on the left; in the
  >   middle, five subtitle buttons | Step Backward / Play/Stop / Step Forward (with Alt, to the previous / next GOP) | Previous Chapter / Current Chapter
  >   Number / Next Chapter / Add Chapter; on the right, playback speed (0.5× to 8×. J slows down, L speeds up, K
  >   stops. Useful for finding where to place chapter points. Up to 2× plays audio without pitch change; faster than
  >   that mutes audio) and **Open Build Output**; at the far right, the current time in orange.
  > - When the Monitor is narrow, speed, Open Build Output, and subtitle buttons hide in that order.
  > - Below the bar is a scrubber with chapter flags.
  > - Home / End moves the playhead to the start / the last frame (as in Encore).
  > - Moving the playhead while the Monitor plays plays on from there, as in Encore (while it is dragged the playback
  >   waits, and plays on once the playhead stays put a moment with the button held, or once the button is let go).
  >   Adding or deleting a clip, an audio clip or a slide stops the playback, and so does moving a video clip (the
  >   playhead stays); moving a subtitle or audio clip takes the playhead to where the clip starts now, and the playback
  >   goes on from there. Other edits, such as a trim, or adding or deleting a slideshow's audio, play on with what is
  >   there now.
  > - **Play** on a timeline or slideshow with nothing on it goes one frame on, in black, and stops.
  > - Poster frames are set in the Timeline menu.
- **Menu Viewer**: The canvas for menus. Tab names match the open menu's name. The tab's ▼ lists **Close** (closes this
  menu in the viewer and shows the one opened before it), **Close All** (empties the viewer) and the menus opened in
  this viewer (choose one to switch to it; the other viewers' tabs work the same way).

  > **Details**
  >
  > - The bottom bar has icon buttons (names appear on hover): **Magnification**, **Correct menu pixels to the TV screen**,
  >   **Show / hide safe areas**, **Set button routing**, **Show guides**, **New guide**, **Show normal subpicture** /
  >   **Show selected subpicture highlight** / **Show activated subpicture highlight**, Previous / Next page and markers for pages in between (page number in tooltip).
  > - Active buttons appear pressed-in (initially only the first one).
  > - Subpicture buttons are individual. Pressing one overlays that state's subpicture on all menu buttons; pressing
  >   again removes it.
  > - Add buttons via **Menu ▸ Add Button**.
- **Flowchart**: A diagram of items and links. Nodes can be moved by dragging.
- **Properties**: The sheet for the selected item. If nothing is selected, it shows disc settings.
- **Disc**: Disc name, description, aspect ratio, audio / subtitles, user operations.
- **Layers**: Menu layers (eye and lock icons, `(+)` button sets, `(=1)` to `(=3)` highlights, T for text, % for shapes,
  background is fixed).
- **Library**: DiscCraft-specific presets (menus / buttons / images / backgrounds / layer sets / shapes / replacement
  layers) and your own items (including text items). Below the preview are icon buttons for each type. Clicking one
  shows only that type, as in Encore. Ctrl+Click adds or removes a type from the view (to show them all again, Ctrl+Click
  the hidden ones). The list is outlined, with type icons before names (type name in tooltip on row hover). To the right
  below are icon buttons: **Place**, **Replace**, **Set Background**, **New Menu**, **Add Item**, **Delete Item** (names
  in tooltips; unusable items for the selection are dimmed). A star on an icon marks the set's default menu, the one
  **File ▸ New ▸ Menu** makes, and its default button, the one a timeline dragged onto a menu makes
  ([9.1](09-menus.md#91-how-to-create-them)).
- **Timeline Viewer**: A timeline (waveform) shaped like FilmCraft, with rulers and track headers in Encore's style. Top
  left shows **Timeline:** and **Source timecode:**, with orange timecodes below (Source indicates where the playhead position is
  within the clip file).

  > **Details**
  >
  > - Clips display filenames including extensions (e.g., 00001.m2ts). Below them are thumbnails for the clip start and
  >   each chapter point, arranged up to the next thumbnail (for clips fading in from black, the first visible frame is
  >   shown), and at the end of the last clip its last frame, at the end of its trim (a still clip's picture).
  > - Thumbnails are generated in the background. While playing in the Monitor, generation waits (to keep playback
  >   smooth). Generated thumbnails are cached, so they appear immediately when reopening the project.
  > - Chapter points are numbered flags (starting from 1) in the band below the ruler ticks.
  > - Headers show: Video eye icon, Audio Track speaker icon (track heard in Monitor), Subtitle Track eye icon (track
  >   shown in Monitor), name to the right, and **◂ ▸** at the far right (**Previous Clip** / **Next Clip**): The
  >   playhead moves to the start of the previous/next clip on that track and selects it.
  > - From the last clip, **▸** moves to its end.
  > - Arrows with no destination (◂ at the timeline start) appear dimmed.
  > - Header rows are a lighter gray than the timeline.
  > - Orange timecodes (here and in Monitor) are Encore-style hot text: Drag horizontally to move the playhead one frame
  >   per pixel; click to type a timecode (Enter to go there, Esc to cancel). As in Encore, the playhead goes past the end
  >   of the timeline too (up to 24;00;00;00), and so does a click or a drag on the ruler.
- **Slideshow Viewer**: List and reorder slides, set scaling and transitions.

![Project Panel](../images/en/screen/project-panel.png)

![Properties when nothing is selected (Disc settings)](../images/en/screen/properties-disc.png)

![Library Panel](../images/en/screen/library.png)

## 4.4 Rearranging Panels and Workspaces

Tabs can be dragged to reorder, move to other groups, split, or float. A floating panel is a window of its own, which
can go outside DiscCraft's window or onto another monitor (drag its tab onto a group to dock it again). Close tabs with
middle-click or ×. Reopening from the **Window** menu restores their previous location. Right-clicking a tab opens a
menu with the Panel Menu's items plus **Close Other Panels in Frame**. Layouts are automatically saved per workspace.
Keys pressed in a floating window ([chapter 19](19-shortcuts.md)) do what they do with the panel in DiscCraft's window;
only Alt for the menu bar and Ctrl+F6 to the next panel are to be pressed in DiscCraft's window.

The **≡** at the right end of each group's tab strip opens the Panel Menu: **Undock Panel**, **Undock Frame** (for the
whole group), **Close Panel**, **Close Frame**, **Maximize Frame** (the group fills the window; click again, now showing
**Restore Frame Size**, to restore other groups). Flowchart, Library and Character have their own items below them.

**Window ▸ Workspace** lists four built-in workspaces and any you have saved.

| Name | Frontmost Elements |
|---|---|
| Default | Encore's default layout (all groups) |
| Menu | Menu list, Menu Viewer, Layers |
| Navigation | Flowchart |
| Build | Build Panel and Disc |

**New Workspace…** saves the current layout with a name (max 32 workspaces, names up to 64 characters). **Delete
Workspace** and **Reset “‹name›”** are also here. You can also switch via the **Workspace** combo box at the right end of
the Tools panel.
