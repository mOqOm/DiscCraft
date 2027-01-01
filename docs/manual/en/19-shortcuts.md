# 19. Keyboard Shortcuts

[Contents](README.md) · Previous: [18. Preferences](18-preferences.md#18-preferences) · Next: [20. Command Line and Scripts](20-command-line.md#20-command-line-and-scripts)

> **In this chapter**
>
> - Look up keyboard shortcuts

The Mac column uses the symbols of the Mac menus: ⌘ is Command (Ctrl on Windows), ⌥ is Option (Alt), ⇧ is Shift and
⌦ is forward delete (Delete on Windows; fn+delete on a Mac laptop). Depending on the system's settings, the F keys
are pressed with fn on a Mac. ⌘M (New Menu), ⌘W (Close) and ⌥⌘H (Flip Horizontal), which the Mac uses for itself, are
DiscCraft's commands; the system's Minimize moves to ⌃⌘M and Hide Others goes without a shortcut. Some shortcuts (such as Ctrl+Z) do not work
while entering text (Ctrl+Z then takes back typing in the field; once Enter applies the field, the field lets go of
the keyboard and Ctrl+Z undoes the change. After Tab moves to the next field, Ctrl+Z / Shift+Ctrl+Z are Undo / Redo
as long as nothing is typed there). A text field's menu (a right-click, the context-menu key or Shift+F10 on it) has
Undo, Redo, Cut, Copy, Paste, Delete and Select All, which work on what is typed; what is typed stays while the menu is
open. In the Properties panel's **Name:** and **Button text:** fields, Esc puts the name back as it was, and a save, a
close, an exit, the other keys that work there (those with Ctrl, Alt or a function key) and a command of the
control channel ([21](21-mcp.md#21-using-disccraft-from-ai-agents-mcp)) while one has the keyboard apply
what is typed there first, as does a click on another tab of the panel's group (**Character**, **Metadata** and the
others). A click on the menu bar does not: while a menu is open, what is typed waits, and when the menu closes with no
command chosen (Esc, or a click on the bar) the field has the keyboard again to go on typing, as in Encore. A command
chosen from the menu applies it first, except **Edit ▸ Undo**, **Redo** and **History**, which take back the project's
steps and leave what is typed in the field; a click elsewhere while the menu is open applies it as the menu closes.
DiscCraft has not been tried on a Mac yet ([1.1](01-about.md#11-what-you-can-do-with-disccraft)).

## 19.1 File and Project

| Windows / Linux | Mac | Action |
|---|---|---|
| Ctrl+N / Ctrl+O / Ctrl+S / Shift+Ctrl+S | ⌘N / ⌘O / ⌘S / ⇧⌘S | **New Project** / **Open** / **Save** / Save As |
| Shift+Ctrl+W | ⇧⌘W | **Close Project** |
| Ctrl+I | ⌘I | **Import ▸ Asset…** |
| Shift+Ctrl+I / Shift+Ctrl+K / Shift+Ctrl+U | ⇧⌘I / ⇧⌘K / ⇧⌘U | **Import ▸ Menu…** / **Pop-up Menu…** / **Menu Page…** |
| Shift+Ctrl+T / Shift+Ctrl+G | ⇧⌘T / ⇧⌘G | **Import ▸ Timeline…** / **Slideshow…** |
| Shift+Ctrl+L | ⇧⌘L | **Check Project…** |
| Alt+Ctrl+Space, Shift+Space | ⌥⌘Space, ⇧Space | **Preview** |
| Ctrl+Q | ⌘Q | Exit (in the app menu, DiscCraft, on a Mac) |

## 19.2 Create and Edit

| Windows / Linux | Mac | Action |
|---|---|---|
| Ctrl+M / Ctrl+T / Ctrl+G | ⌘M / ⌘T / ⌘G | **New Menu** / **New Timeline** / **New Slideshow** |
| Shift+Ctrl+N | ⇧⌘N | **File ▸ New ▸ Folder…**: a new folder in the Project panel, named first in **New Folder Name**, beside the chosen item, inside the chosen folder, at the top with nothing chosen (only while the Project panel is the one in use) |
| Ctrl+Z / Shift+Ctrl+Z | ⌘Z / ⇧⌘Z | **Undo** / **Redo** |
| Ctrl+X / Ctrl+C / Ctrl+V / Ctrl+D | ⌘X / ⌘C / ⌘V / ⌘D | **Cut** / **Copy** / **Paste** / **Duplicate** (Also of the subtitle clip selected in the Timeline Viewer: Paste puts it at the playhead; Duplicate copies the subtitle track shown in the Monitor. See [11.2](11-subtitles.md#112-editing)) |
| Shift+Ctrl+V | ⇧⌘V | **Paste as Subpicture** (The copied graphic layer becomes the selected button's subpicture) |
| Delete | ⌦ | **Clear** (Also of the clips selected in the Timeline Viewer: video, audio or subtitle. See [6.2](06-timelines.md#62-multiple-video-clips)) |
| Ctrl+A / Shift+Ctrl+A | ⌘A / ⇧⌘A | Select All / Deselect All (of the menu's buttons; in the Project panel, of its rows; in the Slideshow Viewer, of the slides; in the Timeline Viewer, of the clips) |
| Alt+Ctrl+R | ⌥⌘R | **Rename…** |
| Ctrl+E | ⌘E | **Edit Original** |
| Ctrl+W | ⌘W | **Close** (Closes the menu, timeline, slideshow, or chapter playlist shown in the viewer you clicked last; the one opened there before it is shown, if any. The items remain. With another panel in use, such as the Project panel, it does nothing.) |
| Shift+Delete, Shift+Backspace | ⇧⌦, ⇧⌫ | **Ripple Delete** (Removes the selected clips in the Timeline Viewer and closes the gap behind them, and nothing with nothing selected; a subtitle clip closes up only its track, and with several clips each track closes up on its own) |
| Alt+Shift+Ctrl+R / Alt+Shift+Ctrl+H | ⌥⇧⌘R / ⌥⇧⌘H | **Replace Asset…** / **Locate Asset…** (For the asset selected in the Project panel) |
| Shift+`*` on the numeric keypad, Shift+Ctrl+8 | ⇧`*` on the numeric keypad, ⇧⌘8 | **Set Poster Frame** (For the chapter at the playhead. Pressing only `*` on the numeric keypad, or `*` on the main keyboard, adds a chapter point) |
| Ctrl+F | ⌘F | **Update Markers from Source (Replace All Markers)** (For the timeline in the Timeline Viewer) |
| Alt+Ctrl+T | ⌥⌘T | **Bring Tracks Into View** (Scrolls the timeline just far enough to show the chosen audio and subtitle tracks) |
| Shift+Ctrl+F | ⇧⌘F | **Save Frame as File…** (Saves the frame at the playhead in the Timeline Viewer as a PNG with square pixels) |
| Shift+Ctrl+M | ⇧⌘M | **Edit Menu in PhotoCraft** |
| Ctrl+K | ⌘K, ⌘, | **Preferences…** (in the app menu, DiscCraft, on a Mac, where ⌘, opens it too) |

## 19.3 Object

| Windows / Linux | Mac | Action |
|---|---|---|
| Ctrl+B | ⌘B | **Convert to Button** |
| Ctrl+J | ⌘J | **Convert to Replacement Layer** |
| Alt+Ctrl+B | ⌥⌘B | **Create Subpicture** |
| Ctrl+L | ⌘L | **Specify Link…** |
| Shift+Ctrl+O | ⇧⌘O | **Drop Shadow…** |
| Alt+Ctrl+H / Alt+Ctrl+V | ⌥⌘H / ⌥⌘V | **Flip Horizontal** / **Flip Vertical** |
| Ctrl+] / Shift+Ctrl+] | ⌘] / ⇧⌘] | **Bring Forward** / **Bring to Front** |
| Ctrl+[ / Shift+Ctrl+[ | ⌘[ / ⇧⌘[ | **Send Backward** / **Send to Back** |
| Ctrl+Alt+M | ⌥⌘M | **Save Menu as Template…** |
| V / A / M / R / T / Y / Z | V / A / M / R / T / Y / Z | Select / Direct Select / Move / Rotate / Text / Vertical Text / **Zoom Tool** (Hold the key down to use the tool for a moment: when the key is let go, the tool before it comes back) |

## 19.4 View and Playback

| Windows / Linux | Mac | Action |
|---|---|---|
| Space | Space | **Play** / **Stop** |
| L / J / K | L / J / K | **Play Faster** (Normal speed if stopped) / **Play Slower** (0.5× if stopped) / **Stop** |
| + / - / \\ | + / - / \\ | **Zoom In** / **Zoom Out** / **Fit in Window** (the Menu Viewer when it is in front, otherwise the Timeline Viewer) |
| Ctrl+. / Ctrl+, | ⌘. / — | **Zoom In** / **Zoom Out** too |
| Ctrl+1 | ⌘1 | **Actual Size**: the Menu Viewer at 100% |
| Ctrl+2 | ⌘2 | **Show Menu Image**: the menu without its subpicture highlights (like Ctrl+3 to 5, only while working in the Menu Viewer) |
| ← / → | ← / → | Back 1 Frame / Forward 1 Frame (as in Encore, Forward goes on past the end of the timeline, where the Monitor shows black, up to 24;00;00;00). A slideshow: the previous / next slide |
| Wheel over the Timeline Viewer's ruler or tracks | Wheel | Scroll the timeline sideways: forward in time (rolled down) / back (rolled up), as in Encore; two fingers on a trackpad scroll it too, up and down or sideways |
| Ctrl+wheel over the Timeline Viewer | ⌘+wheel | Back 1 Frame (rolled up) / Forward 1 Frame (rolled down), a frame a notch, as ← / → |
| Shift+wheel / Alt+wheel over the Timeline Viewer | ⇧+wheel / ⌥+wheel | Scroll the tracks up and down (Encore has no wheel for that; the plain wheel over the track headings does it too) / zoom in or out about the pointer |
| Home / End | Home / End | Go to Start of Timeline / Go to End of Timeline (its last frame). A slideshow: its start / its last slide |
| Page Up / Page Down | Page Up / Page Down | Go to the previous / next chapter point, or the start or end of a video clip, a subtitle clip or an audio clip. A slideshow: the previous / next slide |
| `*` (numeric keypad) | `*` (numeric keypad) | **Add Chapter Point** |
| Ctrl+3 / Ctrl+4 / Ctrl+5 | ⌘3 / ⌘4 / ⌘5 | Show Subpicture: Normal / Selected / Activated (until Ctrl+2 or another of them; only while working in the Menu Viewer: in another panel the menu items are grey and the keys do nothing, as in Encore) |
| Ctrl+6 / Ctrl+7 / Ctrl+8 | ⌘6 / ⌘7 / ⌘8 | Show Safe Area / Button Route / **Chapter Names** (Ctrl+7 only while working in the Menu Viewer, as in Encore; the item in the View menu works anywhere) |
| Ctrl+: / Shift+Ctrl+: / Alt+Ctrl+: | ⌘: / ⇧⌘: / ⌥⌘: | **Show Guides** / **Snap to Guides** / **Lock Guides** |
| Shift+Alt+Ctrl+: | ⌥⇧⌘: | **New Guide…** |

As in Encore, ← / →, Home / End and Page Up / Page Down move the playhead and choose the slide only while you work in the
Monitor, the Timeline Viewer or the Slideshow Viewer (in another panel, such as the Project, Properties, Library or Layers
panel, they are that panel's keys or do nothing), and with Alt held they do nothing. After the panel you worked in is
closed or goes behind another tab, or after you press the Tools panel in a window of its own or among other
panels, they are the Monitor's too.

## 19.5 Window

| Windows / Linux | Mac | Action |
|---|---|---|
| F1 | F1 | **DiscCraft Help…** (This manual) |
| F2 / F3 / F4 / F5 | F2 / F3 / F4 / F5 | **Build** / **Character** / **Check Project** / **Flowchart** |
| F6 / F7 / F8 / F9 / F10 | F6 / F7 / F8 / F9 / F10 | Layers / Library / Menus / Monitor / Progress |
| F11 / F12 / Ctrl+F2 / Ctrl+F3 | F11 / F12 / ⌘F2 / ⌘F3 | Project / Properties / Styles / Timelines |
| Ctrl+F4 | ⌘F4 | Tools: Close or open the Tools panel (at first the strip below the menu bar), kept with the workspace |
| Alt+Shift+1 to 9 | ⌥⇧1 to 9 | **Window ▸ Workspace**: the first to the ninth workspace of the list |
| Alt+letter | — | Opens the menu of the menu bar with that letter (File F, Edit E, Object O, Menu M, Timeline T, View V, Window W, Help H; in Japanese the letter shows after the name, as in **ファイル(F)**). In the open menu, an item's letter chooses it: Alt+H and then S opens the System Compatibility Report. The arrow keys and Enter choose too. Windows and Linux |
| Ctrl+F6 / Shift+Ctrl+F6 | ⌘F6 / ⇧⌘F6 | The keyboard goes to the next / previous panel, to its first control (Tab then goes on inside the panel) |
| Ctrl+Shift held while DiscCraft starts | — | Asks whether to put the preferences back to their defaults; **Reset** does ([18. Preferences](18-preferences.md#18-preferences)). Windows only |

## 19.6 Lists and Slides

While a row, a tile or a canvas has the keyboard (after Tab or Ctrl+F6, or from a screen reader), it is outlined in
the colour of the panel being worked in (after a key, not after a click), and these keys are its own. The keyboard goes
along to the row they go to:

| Windows / Linux | Mac | Action |
|---|---|---|
| ↑ / ↓ | ↑ / ↓ | The row above / below: choose it (Project panel, Library, the tables of the Menus and Timelines panels, Layers, Chapter Playlist; on the start screen the keyboard only goes to the project) |
| Home / End | Home / End | The first / last row: choose it |
| Shift+↑ / ↓ / Home / End | ⇧↑ / ⇧↓ / ⇧Home / ⇧End | Choose the rows from the one chosen last to there, where a list chooses several (a menu's buttons in the Menus panel and in Layers, the chapters of a chapter playlist); elsewhere as without Shift |
| Ctrl+↑ / ↓ / Home / End | ⌘↑ / ⌘↓ / ⌘Home / ⌘End | Move the keyboard only: nothing is chosen |
| Ctrl+Space | ⌘Space | Choose the row that has the keyboard; where a list chooses several, add it or take it away |
| Enter / Space | Return / Space | The row that has the keyboard: choose it, as a click. In the Project panel Enter opens it, as a double-click (below) |
| ← / → | ← / → | The row that has the keyboard: close / open its folder (Project panel) or its button's set (Layers) |
| ← / → / ↑ / ↓, Home / End, Page Up / Page Down | ← / → / ↑ / ↓, Home / End, Page Up / Page Down | A slide's tile in the Slideshow Viewer: the slide as in the table below, the keyboard along |
| Context-menu key / Shift+F10 | ⇧F10 | The context menu of what has the keyboard (in the Flowchart, of the box chosen, the disc's with nothing else chosen, or of the button row chosen; in the Timeline, at the playhead, of the clip chosen alone, where **Clear Video Clip** and **Ripple Delete** are grey with a sound clip chosen; on a panel's tab, or on its group's strip of tabs, the menu the tab's right-click opens). ↓ goes into it, Esc closes it |

A list is one stop of Tab, as the lists of Windows are: Tab goes into it on its chosen row (on its first row when none
is chosen), the arrows go along inside it, and the next Tab leaves it (Shift+Tab the other way). While a row or a tile
has the keyboard, the window's keys (Delete, Ctrl+X / Ctrl+C / Ctrl+V, Ctrl+D, Ctrl+Z and the others in this chapter)
work on what is chosen, as after a click on it; only Space presses the row instead of **Play** / **Stop**.

In the Timeline Viewer, Ctrl+F6 gives the keyboard to the timeline; the viewer's keys (Space, ← / →, Home / End,
Page Up / Page Down, Delete) work there as after a click on it. In the Menu Viewer and the Flowchart, Ctrl+F6 gives the
keyboard to the canvas, and the panel's keys work there as after a click on it (in the Menu Viewer the arrows move the
chosen buttons and Delete removes them). Tab and Esc leave them.

Tab also stops on the headings of a table's columns (Enter or Space sorts by that column, as a click) and on the buttons
drawn as a picture (the Tools panel's, a panel's menu ≡, a group's triangle); they are outlined so too. In a panel that
scrolls (Properties), the control Tab goes to (a text or number field, a list, a check box, a button) is scrolled into
sight.

The others belong to the panel clicked last, or the one the keyboard went into last:

| Windows / Linux | Mac | Action |
|---|---|---|
| ↑ / ↓ | ↑ / ↓ | Project panel: the row above / below (a folder's too) |
| Enter | Return | Project panel: open the chosen item, as a double-click: a timeline in the Timeline Viewer, a menu in the Menu Viewer, a slideshow in the Slideshow Viewer, a chapter playlist in the Chapter Playlist Viewer, a playlist in Properties; a timeline and a slideshow bring the Monitor forward too, as in Encore. Its viewer comes forward also when the item was chosen already; an asset is chosen (the preview at the top of the panel shows it). A chosen folder opens or closes |
| ← / → | ← / → | Project panel: close / open the chosen folder |
| Home / End | Home / End | Project panel: the first / last row. Slideshow Viewer: the first / last slide |
| ← / → / ↑ / ↓ | ← / → / ↑ / ↓ | Slideshow Viewer: the slide to the left / right / above / below |
| Page Up / Page Down | Page Up / Page Down | Slideshow Viewer: the previous / next slide |

## 19.7 Project Preview

In the preview's window ([13.1](13-preview.md#131-project-preview-preview-without-building)).

| Windows / Linux | Mac | Action |
|---|---|---|
| ← / → / ↑ / ↓, Enter | ← / → / ↑ / ↓, Return | The remote's arrows and Enter |
| 1 to 9 | 1 to 9 | Press the menu's button of that number |
| Space | Space | Pause / play |
| Ctrl+← / Ctrl+→ | ⌘← / ⌘→ | Previous Chapter / Next Chapter |
| Home / Insert | Home / — | The remote's Title / Menu |
| End | End | Run the End Action |
| Ctrl+= / Ctrl+- | ⌘= / ⌘- | Show the picture larger (100%) / smaller (50%) (also + / - on the numeric keypad) |

## 19.8 Dialogs

When a dialog opens, the keyboard is on its first field (its text chosen, to be typed over), or on its default button
when it has no field. Tab and Shift+Tab go round the dialog's controls and stay in it; a group of radio buttons is one
stop, and its arrows choose. In **Preferences**, the list of pages on the left is one stop of Tab, and ↑ / ↓ / Home /
End choose the page.

| Windows / Linux | Mac | Action |
|---|---|---|
| Enter | Return | The default button (**OK**, **Close**, **Yes**), also from a field: what was typed there counts. Not while the default button is grey, and not the Enter that ends typing with an input method (the next Enter is the dialog's) |
| Esc | Esc | **Cancel**: the dialog closes and changes nothing |
| Space | Space | Press the button or the check box that has the keyboard |

When the dialog closes, the keyboard goes back to what had it before it opened (a row, the timeline, a field), and the
next key works there. While typing in a dialog's field, the window's shortcuts (Space, Delete, the letters of the
tools, Ctrl+Z, Ctrl+D…) do not run: the keys go into the field.
