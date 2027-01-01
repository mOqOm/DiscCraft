# 9. Making Menus

[Contents](README.md) · Previous: [8. Playlists and Chapter Playlists](08-playlists.md#8-playlists-and-chapter-playlists) · Next: [10. Building the Navigation](10-navigation.md#10-building-the-navigation)

> **In this chapter**
>
> - Create menus and place buttons, text, and shapes
> - Set highlight colors for buttons or create motion menus
> - Rebuild menus in PSD

## 9.1 How to Create Them

| Method | Result |
|---|---|
| **File ▸ New ▸ Menu** (Ctrl+M) | The default menu of the set the **Library** shows (**Plain Dark** to begin with; **Blank Menu** for an empty one with guides) |
| **File ▸ Import ▸ Menu…** (Shift+Ctrl+I) | Turns a PSD / `.pcraft` file into a menu. Groups starting with `(+)` become buttons |
| **File ▸ New ▸ Pop-up Menu** | The same menu as a Blu-ray pop-up menu ([16.1](16-bluray.md#161-pop-up-menus)) |
| A preset in the **Library** for **New Menu** | Creates from a DiscCraft-specific template |
| Right-clicking a menu in the **Library** | **Create New Menu**, **Create New Pop-up Menu**, or **Create New Menu Page**: a new page of the open menu with that menu's buttons over the open menu's background |
| **Menu ▸ Add New Page** | The next page of the open menu (same background and settings; see "Menu Pages" below) |

The first menu you create, other than a pop-up menu, automatically becomes the **Title Button**, and the **First Play** too while no timeline has
been made (as in Encore). If you made the timeline first, set the First Play to the menu if the disc should open there
([10.1](10-navigation.md#101-first-play-and-title-button)).

![Menu window](../images/en/menus/window-menu.png)

> **Details**: the menu that **New Menu** makes
>
> - As in Encore, it is the default menu of the set shown in the **Library**, whichever item is selected there. To choose
>   it, right-click a menu in the Library and choose **Set as Default Menu**. A star on the item's icon marks it.
> - Each set has its own default menu, one for NTSC projects and one for PAL projects. DVD and Blu-ray projects share it.
> - In the **General** set it is **Plain Dark** until you choose another. In a set of your own it is the set's first menu
>   until you choose one. When the set has no menu, **New Menu** makes an empty menu.
> - To get an empty menu every time, as earlier versions made it, make **Blank Menu** the default.
> - DiscCraft's own menus and the ones you save are made in the project's size and shape. (Encore's are files of a fixed
>   size, so there the menu may be SD in an HD project.)
> - A background of the Library can be the default too: it makes a menu with no buttons.
> - Each set also has a default button, the same one for NTSC and PAL: what is dragged from the Project panel onto a menu
>   makes that button, linked to it ([17.7](17-advanced.md#177-five-ways-to-link-buttons)). Right-click a button in the Library and
>   choose **Set as Default Button**. In the **General** set it is **Wide Button** until you choose another.
> - A button the Library's **Place** puts on a menu, and one pasted on it, goes where Encore puts it: from the top-left
>   corner of the title-safe area (a button you added from a menu: from where it was on that menu) down a column, a button high
>   each time, past the buttons in the way (it may touch them), then into the next column a button wide. It stays as far
>   inside the right and bottom edges as it starts from the left and top. When there is no room, it goes to the middle,
>   over what is there. (Encore steps by each library button's own spacing.) A button dragged onto the menu is centred
>   where it is dropped and kept inside the frame (Encore lets it hang over the edge).
> - **New Set…** starts with a copy of the default menu and the default button of the set shown. A menu or button you chose
>   as a default cannot be deleted until you choose another, also when it is the default of the other television standard
>   only.
> - When the file of a default menu is gone, the status bar says so and no menu is made; such an item can be deleted.

The layer names in PSD or PhotoCraft files exported by DiscCraft (Background, Highlight, Video Thumbnail, Text, Page),
and the names DiscCraft assigns within the project (buttons added without text, unnamed chapters, Previous / Next for
chapter indexes), are displayed in the display language.

PSD layer name conventions: Groups starting with `(+)` are buttons (including `(+#)` chapter, `(+>)` next page, and
`(+<)` previous page buttons from chapter indexes created by Encore; their types match accordingly). `(=1)` / `(=2)` /
`(=3)` are button highlights (subpictures), drawn in colors 1 / 2 / 3 of the menu's Color Set.

> **Details**
>
> - `(%)` is a Video Thumbnail button, `(^)` is Auto Activate
> - When the Color Set is **Automatic**, colors are taken from layers: The color of the first button layer (the last
>   opaque pixel of each layer) becomes Highlight Group 1; the next button whose colors do not go with it becomes
>   Group 2; buttons whose colors go with a group join it (the first one they go with); others use Group 1. Colors go
>   together when each layer both buttons have is of the same color and as strong (a button without a `(=2)` layer goes
>   with one with it, and the group takes the colors it has none of yet from that button). The color of a layer below
>   100 % opacity is drawn fainter, as in Encore (the DVD contrast is 16 times the square of the opacity: 20 % gives 1,
>   40 % 3, 50 % 4, 80 % 10, at most 15). Colors of another strength do not go together (40 % and 100 % are in other
>   groups; 5 % and 10 % both give 0 and are alike). A PSD with pages (`(#)` groups) has one Color Set
>   for the whole menu: its buttons are counted page by page, the first page first, so Group 2 can be a later page's
>   color (as in Encore). A PSD imported as a page of a menu goes on from that menu's colors
> - Colors without layers are 47% of a light color
> - The button area includes all layers in the Layer Set (including hidden ones), but only the button's own highlight
>   layer appears when selected
> - Sets without highlight layers (images converted to buttons) do not show highlights when selected (buttons created in
>   DiscCraft with no subpicture or text highlight display a frame instead)
> - Moving, resizing, flipping or rotating a button moves its Layer Set's picture with it (as in Encore). Layers above
>   the button sets in the PSD (such as a shade over the whole menu) stay on top of the buttons
> - A PSD keeps the shape of its pixel aspect ratio (Photoshop's **Image ▸ Pixel Aspect Ratio**) and is fitted into a
>   DVD menu's frame (as in Encore): one of square pixels of 640×480 lies over the 703 pixels from x 9 with black at the
>   sides (on PAL too), one of square pixels of 720×480 over 719×436 from (1, 22) with black above and below, where
>   Encore draws them (in a box as wide as the frame shows by Adobe's pixel aspect ratios, 0.9091 and 1.2121, PAL's
>   1.0940 and 1.4587). A PSD that does not state its pixel aspect ratio has square pixels, of the frame's size too, as
>   in Encore (a 720×480 one is 436 lines high). A 720×480 one of D1/DV NTSC (0.9091) pixels (720×576 of 1.0940 on PAL)
>   fills the frame; the PSDs DiscCraft writes for a menu state the frame's pixels so (and PhotoCraft keeps them), and a
>   menu whose PSD filled the frame in an earlier version keeps it there. Its buttons, highlights and video thumbnails
>   lie over the PSD's picture. Each edge of a button lies at the frame's pixel nearest its place in the PSD, as in
>   Encore (for a PSD of square pixels, on a DVD menu and on an HD Blu-ray menu, by where it is fitted before it is
>   rounded to whole pixels, as Encore places its highlights and buttons); on a 16:9 menu, a PSD a little narrower than 16:9 (854×480 and the like) places its
>   buttons across by its width before rounding, as Encore places its highlights (the picture is rounded to whole
>   pixels, so a highlight may lie up to a pixel from the button in the picture). The buttons of a PSD imported before
>   this version keep their places. On an HD Blu-ray menu, too, the PSD is fitted into the 1920×1080 frame (1280×720
>   for 720p) at its own shape (a 4:3 PSD 1440×1080 from x 240, as in Encore), one of square pixels over the pixels
>   Encore draws it in, as on a DVD menu (a 1366×768 one over 1280×719 from y 1 on 1280×720). A menu made from a PSD
>   before this version keeps its PSD
>   stretched over the frame (also when it is taken in again with **Edit Menu in PhotoCraft**; import it again or
>   replace it with **Menu ▸ Replace Menu…** to fit it)
> - An imported menu is 4:3 or 16:9 by the PSD's size and pixel aspect ratio, as in Encore, not by the disc's aspect
>   ratio: a PSD of square pixels with 480 lines is 4:3 up to 744 wide and 16:9 from 748. A small 16:9 picture (such
>   as 640×360) makes a 4:3 menu, a large 4:3 one (such as 960×720 or 1440×1080) a 16:9 menu, in a PAL project too. A
>   PSD of the frame's size that does not state its pixel aspect ratio is 4:3, as one of square pixels. Changing the menu's **Aspect
>   Ratio** in its properties fits the PSD anew at the new shape, as Encore does, and its buttons, text and images move
>   with it. PSDs that state pixels that are not square (such as a 720×480 one of 0.9091), PSDs of the frame's own
>   pixels, and PSDs of square pixels Encore keeps where they lie stay where they are (and show at a changed shape):
>   Encore fits anew those 650 to 1199 pixels wide and under 656 lines high (such as 720×480, 854×480, 800×600 and
>   1024×576), but for most of those 685 to 790 wide and 515 lines or more (such as 720×540 and 768×576), and keeps
>   the others (such as 640×480, 960×720, 1280×720 and 1920×1080)

Top-level groups whose names start with `(#)` become menu pages. Each such group creates a page (those lower down come
first; the name after `(#)` is irrelevant), and the buttons within that group are the buttons for that page.

> **Details**
>
> - Hidden page groups do not become pages
> - Only buttons within the group appear on the page; other layers in the group (images or text not in a button set) do
>   not appear, just as Encore does not show them in Blu-ray menus
> - Such images must be included in a button set, or placed outside the page group if they should appear on all pages
> - `(+)` groups outside page groups are buttons for the first page; non-button layers outside these appear on all pages
> - If there are no buttons outside page groups, the bottom-most page group is the first page (Encore creates an empty
>   first page there)
> - In Blu-ray, transitions between these pages do not stop the background

PSD layer styles (Stroke, Glow, Shadow, etc.) are included in the menu image as they appear in the PSD.

Turning on **Export Highlights in Rich Color** (in the **Basic** tab of the menu properties) displays these layers in
their original colors (gradients and blurred edges intact) in Blu-ray.

> **Details**
>
> - `(=1)` to `(=3)` layers make highlights of their pixels whose alpha is 64 or more (about a quarter), as in Encore,
>   whatever the layer's opacity (a layer at 20 % is a highlight wholly; how strong its color is drawn goes as the
>   **Automatic** Color Set above says). **Export Highlights in Rich Color** shows them
>   at their opacity
> - Buttons with only `(=1)` layers show that layer when Selected and Activated
> - Buttons with `(=2)` or `(=3)` layers show `(=1)` for Normal, `(=2)` for Selected, and `(=3)` for Activated (showing
>   nothing if that layer is missing)
> - The **Normal** / **Selected** / **Activated** buttons in the Menu Viewer display similarly
> - The Project Preview keeps the Color Set colors, like Encore's preview
> - DVD highlights keep the Color Set colors

### Menu Pages

Use **Menu ▸ Add New Page** to create the next page of the open menu (same background and settings). A page is a single
menu with empty content, so buttons are placed on that page. In the Menus panel a menu with pages is still one row, and
the button table under it lists the buttons of every page with a **Page Number** (0 for the first page); choosing a
button's row shows its page in the viewer. The current page appears in the Viewer tabs. You can also switch pages using
the arrows below the viewer.

> **Details**
>
> - In the Layers panel, layers for the first page appear above those for subsequent pages as `(#) Page n` groups (the
>   last page is at the top). Clicking a group displays that page; expanding it with the arrow shows its layers
> - For menus created from PSDs, PSD layers are listed as-is (names, nested groups, visibility eyes for hidden layers,
>   `(+)` marks for button sets). Initially, only the `(#)` group of the currently displayed page is expanded. Expanded
>   or collapsed groups remain so when switching pages
> - Clicking a button set or a layer within it selects that button. A set's eye is darker than the others and changes
>   nothing (the button is not hidden), as in Encore; a button hidden by its set's eye in an earlier version stays
>   hidden, and clicking that eye shows it again. Text, images, and buttons added in DiscCraft appear above PSD layers,
>   and their eyes hide them
> - The eye of any other PSD layer (a picture, a group or a layer in one, a layer in a button set, the background) shows
>   or hides it on this menu only, as in Encore: the Menu Viewer, the built disc and the menu written out as a PSD
>   follow it, **Undo** takes it back, and a duplicated menu keeps its own. The PSD file stays as it is; a PSD edited
>   outside and taken in again (**Edit Menu in PhotoCraft**) brings its own eyes. Another PSD set as the menu's background
>   also comes as it is: its eyes, and its layers where they are and as large, none moved or deleted with the **Direct
>   Select Tool** (a picture or a video put under the PSD changes none of them). The eye of a `(=1)`–`(=3)` layer in a
>   button set (its highlight) does not change, as in Encore
> - A PSD layer or group locked in Photoshop (any of its locks: transparency, pixels, position, artboard or all) shows a
>   lock in the Layers panel, as in Encore, a button set too; the layers in a locked group show none but are locked with
>   it, and a `(=1)`–`(=3)` layer in a set has no lock. A locked layer, or one in a locked group, is not chosen in the
>   Menu Viewer: the **Direct Select Tool** picks the layer under it and does not move, resize or delete it, and its row
>   in the Layers panel chooses nothing (with the keys too). A chosen layer that is locked (also by **Undo** or **Redo**)
>   is let go, with the button over its set; what is chosen with it stays. A button whose set is locked is not chosen
>   by a click or a marquee of the **Selection Tool**, nor by **Edit ▸ Select All**; choose it in the Menus panel to
>   set its links. A locked group around button sets, such as a page's `(#)` group, locks its other layers but not
>   the sets nor their layers, as in Encore. Click the lock to unlock the layer or the group (the status bar says
>   **Layer unlocked**) and again to lock it (**Layer locked**), one **Undo** a click (the step is named
>   **Change Layer Lock**). The lock is this menu's: the PSD file stays as it is, the PSD that **Edit Menu in PhotoCraft**
>   opens has it, and another PSD, **Replace Menu…** and a PSD taken in again bring their own locks, as in Encore. A
>   menu made in 0.1.0-alpha.31 or earlier from a PSD with locks has those layers and buttons locked now (the locks were
>   not read): unlock them here to move them as before. A lock changes nothing on the disc
> - In the Links list, select a page via Menu Name ▸ **Page n**
> - The **Color Set** (**Automatic**, **Menu Default**, a named set or **Custom**, with its colors from **Menu ▸ Edit Menu Color Set…** and the
>   highlight colors of the menu sheet) and **Automatically Route Buttons** belong to the whole menu, as in Encore: set
>   on any page, they go to every page, and Properties shows the same on each page. A project saved by an earlier
>   version whose pages differ in them opens with the first page's Color Set on every page, and with **Automatically
>   Route Buttons** off when a page had it off (the pages that had it on keep their arrows following the layout, so
>   every arrow goes where it went)
> - In Blu-ray, pages are combined into one menu, so switching pages only changes the buttons and page image; background
>   video and menu audio continue without stopping. This requires pages to have the same background, audio, length, and
>   loop settings as the first page (as created by **Add New Page**), no **End Action** of their own that differs from
>   the first page's, and a maximum of 254 pages (the number of images does not matter). Otherwise, each page is built
>   as a separate menu, and switching pages restarts playback from the beginning
> - Pop-up Menu pages appear together above the title ([Blu-ray](16-bluray.md#16-making-a-blu-ray-disc)). In DVD, each
>   page is always a separate menu

## 9.2 Buttons

- **Menu ▸ Add Button**, or select existing Text / Image / Shape and choose **Object ▸ Convert to Button** (Ctrl+B)
- Drag to move, use handles to resize, Shift-click for multiple selection
- **Object ▸ Align / Distribute / Arrange** (Bring Forward Ctrl+], Bring to Front Shift+Ctrl+], Send Backward Ctrl+[,
  Send to Back Shift+Ctrl+[). Turning on **Align Relative to Safe Area** uses the safe area frame as the reference
- **Object ▸ Align ▸** **Left Edges** / **Horizontal Centers** / **Right Edges**, **Top Edges** / **Vertical Centers** /
  **Bottom Edges**: lines the selected buttons up on the edge or center of all of them together (of the safe area
  frame with **Align Relative to Safe Area** on). Select two or more buttons (one is enough relative to the safe area)
- **Object ▸ Distribute ▸** **Vertically** / **Horizontally**: makes the gaps between the selected buttons equal. With
  **Distribute Relative to Safe Area** on, they are spread over the whole safe area frame
- As in Encore, the rows of the **Object** menu (in the menu bar and in the Menu Viewer's right-click menu) and their
  keys (such as Ctrl+B and Ctrl+L) work with the Menu Viewer or the Layers panel in use. With the Project, Menus,
  Timelines, Build, Properties, Character, Metadata, Library or Styles panel or the Timeline Viewer in use, they are grey
  and their keys do nothing, whatever is chosen: after typing a value in Properties, say, **click the Menu Viewer to
  use them**. With the Menus panel in use, the arrow keys do not move the buttons chosen there either
- **Edit ▸ Deselect All** (Shift+Ctrl+A): deselects every button selected in the menu
- **Cut / Copy / Paste / Duplicate** (Ctrl+X / Ctrl+C / Ctrl+V / Ctrl+D), **Clear** (Delete). A copy keeps the name, the
  link and the look (effects, text format, drop shadow, subpicture, video thumbnail, PSD button set), also when pasted
  into another menu; on a DVD's menu of the other shape (16:9 from 4:3, or back) it is as wide on the screen, as in Encore:
  three quarters as wide on 16:9, four thirds on 4:3, across from the left edge of the top one pasted, which stays. Pasted
  into another project, it keeps the look; a link that leads to nothing of the same name there is unset. When a row of
  the Project panel was copied last, **Paste** in the Menu Viewer puts a button for it (or its sound or picture) on the
  menu instead, and makes no copy of the item ([5.3](05-assets.md#53-about-assets)). Buttons copied in another DiscCraft
  window after the row are what it pastes then
- **Link**: right-click a button and choose where it goes from **Link**, at the top of the menu (timelines and their
  chapters, slideshows, playlists, other menus and their buttons); it sets all the selected buttons. **Specify Link…**
  below it opens the dialog. Other ways: [17.7](17-advanced.md#177-five-ways-to-link-buttons)
- A menu takes up to 254 buttons. A DVD has the first 36 of them: the others stay in the menu's picture, but cannot be chosen
  on the disc. When a PSD with more is imported into a DVD project (or takes the place of a menu), **Too Many Buttons** says
  so, as in Encore, and the project check does until there are 36 or fewer. A Blu-ray Disc has them all
- Set the **Default button** (the button highlighted when the menu opens, where the arrow keys start) via
  Properties or right-click
- For 16:9 DVD menus, if there are 18 or fewer buttons, highlights for 4:3 TVs viewing the menu in letterbox are
  included. With more than 18, highlights move on 16:9 TVs but do not align with buttons on 4:3 TVs, and the project
  check warns (Encore converts buttons exceeding 18 to objects)
- Buttons can overlap during editing, but overlapping ones show red frames, and the project check reports "Buttons
  overlap." The disc can be built with them, as in Encore, though some DVD players may not select them well
- A menu without buttons goes on the disc too, as in Encore. There is nothing to press on it: after its duration it goes on
  to its end action, and a menu that is held stays until the viewer presses the remote's Title button or Stop
- Use **Object ▸ Convert to Object** to revert a button to text. On a menu made from a PSD, the button's set (its text
  and pictures) stays on the menu as a picture. As in Encore, the set becomes a plain group without its `(+)` (so in the
  Layers panel too), and its `(=1)`–`(=3)` layers (the highlight) are shown as part of the picture. A button you moved,
  resized, flipped or rotated keeps that place, size and orientation as an object, on the menu, on the disc and in the
  PSD written out. Its video frame stays where the button had it, also where you moved it inside the button with the
  **Direct Select Tool**, and keeps the picture it showed when you converted it, as in Encore: a poster frame set later,
  **Motion Buttons** and deleting the timeline or the asset it was taken from do not change it (the project keeps the
  picture itself, at the frame's size). The menu written out as a PSD keeps it a group, with the picture in its video
  frame's layer, so taking the PSD in again does not make it a button. **Undo** makes it a button again
- On a menu made from a PSD, deleting a button with **Clear** (Delete) takes its set off the menu and the Layers panel
  too, and the menu written out as a PSD leaves the set out (as in Encore). **Undo** brings it back. To split a menu with many buttons in
  two, duplicate the menu and delete the buttons each copy does not need
- On a menu made from a PSD, the **Direct Select Tool** (A) picks the PSD's layers one at a time, as in Encore: click a
  layer to choose it (the topmost one shown under the pointer; DiscCraft's own text, images and buttons come first), and
  its row in the Layers panel and the button whose set holds it are chosen with it. Shift-click adds a layer or takes it
  away; in the Layers panel, clicking the row of a layer that is no group chooses it, a hidden highlight (`(=1)`) too.
  Each chosen layer shows a blue line with eight white handles and its center. Drag to move the chosen layers (a press
  on a layer not chosen yet chooses it and moves it at once), drag a handle to resize them: a corner keeps the opposite
  corner, a side changes one side, Shift on a corner keeps the shape and Alt resizes about the center. The arrow keys
  move them one pixel of the PSD (Shift: ten); presses one after another are taken back by one **Undo**, as are those on
  buttons chosen alone with the Selection Tool. A button follows its set: it covers the set's layers as they are now, a
  resized video frame (`(%)`) stretches the video, and a moved or resized highlight changes the button's highlight.
  The menu, the disc and the menu written out as a PSD show the layers where you put them; the PSD file you imported
  is not changed. **Undo** puts them back (the steps are named **Move** and **Scale**). **Clear** (Delete) takes the
  chosen layers off the menu, as in Encore (the step is named **Clear Objects**): a button whose set keeps other layers
  stays, with its number and links, and covers the layers left (its highlight made of the `(=1)` layers left); a layer
  in no set goes too. When every layer of a set is chosen, the button goes with its set, as Clear takes a button away
  (Encore keeps a button that draws nothing and cannot be clicked, so DiscCraft does not). Deleting a set's video frame
  (`(%)`) takes its button's video thumbnail away (and the picture of a set converted to an object), and the layers under
  it show there. The bottom layer goes too when it has transparency, whatever its name (black is left where nothing is
  drawn); the PSD's Background (without transparency, as Photoshop keeps it) is locked, as in Encore: the tool does not
  pick it and Delete does not take it. The deleted layers leave the menu, the disc, the Layers panel and the menu written out as a PSD; the PSD file you imported
  is not changed. Drag from the viewer's empty
  area around the menu (off a guide) to draw a marquee: as in Encore, it chooses every shown layer it touches (the
  bottom one too, but no hidden highlight nor a layer of another page) with the buttons whose sets hold them, and the
  buttons, texts and images added in DiscCraft it touches, while you drag. Shift+drag turns each layer and added button,
  text and image it touches on or off; a click there chooses nothing. A Shift-click on a button, text or image added in
  DiscCraft also turns it on or off, keeping what else is chosen. On a menu not made from a PSD, the marquee chooses
  the buttons, texts and images it touches (Shift: turns each on or off). Buttons chosen with texts, images or layers
  in no set (the bottom one too) make **Mixed Selection** in Properties, as in Encore; one text or image alone shows its
  sheet. What is chosen together (with a text or an image in it, or layers with added buttons) goes together, as in
  Encore: a drag from any of it moves all of it (a click leaves it chosen), and the arrow keys move all of it one pixel
  (Shift: ten; the layers by the PSD's pixels, the rest by the menu's), a text or an image alone too. Arrow keys pressed
  one after another are taken back by one **Undo**. **Clear** (Delete) takes the chosen texts, images and buttons away (a
  button of a PSD's set with its set) and chooses nothing after (Encore chooses another button then, which a second Delete
  would take away unasked, so DiscCraft does not). **Object ▸ Align** and **Distribute** line all of it up on the edges or
  middle of what each covers. **Copy** (Ctrl+C) and **Paste** (Ctrl+V) make copies of all of it, as in Encore, in no
  button set, and choose them: on the menu it was copied from 20 pixels to the right and down (pasted again, there
  again), on another menu where it was; on a DVD's menu of the other shape as wide on the screen (the places across from
  the left edge of the top one, which stays, and the widths of images, characters and buttons three quarters onto 16:9,
  four thirds onto 4:3; the top one is a button added in DiscCraft, else the last text, else the last image, else the top
  layer; by the shape the menu it was copied from had then, also when that menu is deleted or given the other shape
  since). A layer of the PSD is
  pasted as an image of what it draws (in the folder of the project's menu files, not listed in the Project panel; a
  layer that multiplies or screens what is under it in the PSD is drawn as it is), and buttons go where there is room
  for them. **Cut** (Ctrl+X) also takes it away, as Clear does; layers of the PSD chosen alone are cut so too (kept for
  **Paste as Subpicture**). **Duplicate** (Ctrl+D) makes copies 20 pixels to the right and down and chooses them, leaving
  what Copy kept. A text or an image alone is copied, pasted and duplicated so too. Each is one step of **Undo**
- A right-click in the Menu Viewer selects what a click of the tool selects there, as in Encore (with the **Selection
  Tool** a button, a text or an image; with the **Direct Select Tool** a layer of a PSD too), and on something selected
  keeps all that is selected, together too: its menu (**Cut**, **Copy**, **Clear**, **Align ▸**, **Distribute ▸** and the
  others) is for all of it. For buttons selected with a text, an image or a layer in no set (**Mixed Selection**),
  **Rename…**, **Convert to Object**, **Specify Link…** and **Link** are grey, as in Encore, and so are **Edit ▸ Rename…**
  and **Object ▸ Convert to Object** and **Specify Link…**, whose keys do nothing then. With nothing selected, its
  **Rename…** renames the menu (in the Properties panel's **Name:** field, as **Edit ▸ Rename…** does)
- **Object ▸ Convert to Button** (Ctrl+B) makes each text and image selected a button of its own, also when they are
  selected with buttons or with one another, as in Encore: the buttons selected with them stay as they are, and the new
  buttons are selected. One **Undo** takes it back
- On a menu made from a PSD, **Convert to Button** works on layers in no button set chosen with the **Direct Select
  Tool** too, as in Encore: each layer becomes a set `(+) <the layer's name>` where it is (inside a group that is no
  button, inside it), holding the layer and over it a hidden `(=1)` of the layer's shape (its highlight, in the selected
  color of the color set's highlight group 1). The buttons are added after the others, the lowest layer first, named as
  the layers and linked nowhere. The new buttons are selected, and one **Undo** takes it back (the step is **Convert to
  Buttons**). Converting alone does not change how the menu looks (in the Monitor and on the disc); move a button and
  its set is drawn there. On a PSD with pages, a layer every page shows (at the top level, no button) becomes a button
  of the first page, and the later pages no longer show it (they show no button of the top level). The Layers panel shows the sets, and the PSD that **Edit Menu in PhotoCraft** opens has them
  too; the imported PSD file is not changed. As in Encore, a hidden layer stays hidden in its set; a clipped layer goes
  into its set alone and is no longer clipped (it is drawn whole); a layer that others are clipped to takes them into
  its set (still clipped), its `(=1)` of its own shape, but those of them chosen with it are sets of their own (no
  longer clipped); a layer named `(=1)` (to `(=3)`) becomes its set's highlight
  itself (hidden, no other `(=1)` is made), but a `(=1)` or `(%)` layer made a replacement layer (**(!)** in the place
  of its mark) stays a replacement layer in its set, shown, with a `(=1)` of its shape over it; a set is named
  without the layer's `(=n)`, `(%)` or `(!)` mark. With
  layers of sets chosen with others, the others are converted (the layers of sets stay as they are). It is grey with
  only layers of sets chosen, for the PSD's Background, and on a menu that shows a later page
- Use **Object ▸ Convert to Replacement Layer** (Ctrl+J) to turn selected images or shapes into replacement layers
  (marked with **(!)** in the Layers panel), each image of what is selected together too (what is selected stays). Dragging a still image from the Project panel onto it replaces the layer
  content (centered and sized to fit while maintaining shape; layer opacity, shadow, and rotation remain unchanged).
  Dropping elsewhere creates a new layer. Use **Convert to Object** to revert to a normal layer
- On a menu made from a PSD, **Convert to Replacement Layer** works on the PSD's layers chosen with the **Direct Select
  Tool** too, as in Encore (a layer of a button set too, and with images chosen with it). It puts **(!)** in front of
  each layer's name (in the Layers panel, and in the PSD that **Edit Menu in PhotoCraft** opens), and what is chosen
  stays. One **Undo** takes it back (the step is **Convert to Replacement Layers**). The menu looks as it did, and the
  imported PSD file is not changed. A layer whose name has `(!)` in the file is a replacement layer from the start. A
  layer in no set whose name begins with `(=1)` to `(=3)` or `(%)` is taken too, the **(!)** in the place of that mark
  (`(=1) logo` becomes `(!) logo`), as in Encore. It is grey for a highlight or video frame layer of a button set, a
  button set or page group (`(+)`, `(#)`), and for the PSD's Background
- Dragging a still image from the Project panel onto a replacement layer of the PSD makes the still the layer's picture,
  as in Encore: the top replacement layer shown whose box (where it draws, after its mask) is at that place, also in a
  transparent part of the box and under other layers. On a hidden layer, or a part a mask hides, the still is placed as
  a new image. The still keeps its shape (its pixel aspect ratio too, as its file has it: as in Encore, not as
  **Interpret Footage…** sets it) and goes in the middle of the box, as wide as the
  box or as high, whichever changes the still's own size less, as Encore sizes it: so it may stand out of the box on
  the other side (a square still in a box 160 × 30 is 160 wide and 145 high), and a mask still cuts it. The layer keeps its name, its
  place among the layers, its eye and its button set, and one **Undo** takes it back (the step is **Replace**). The
  imported PSD file is not changed: the PSD with the still in it is written into the folder of the project's menu
  files. A layer moved with the **Direct Select Tool** takes the still in the box where it was moved. The button whose
  set holds the layer covers the set as it is with the still, as when a layer of the set is moved. The still and the
  PSD are read first, in the background (the status bar says what is being read). The PSD written has the menu's PSD's
  name, with -2, -3 and on when that name is taken (the PSD of an earlier drop gives its name without the number)
- **Window ▸ Character** (F3) shows settings only for the selected text or button text (same rows as Properties). If nothing
  is selected, it shows settings for the next text you type: Size, Color, Font, Style, Formatting.

  > **Details**
  >
  > - Text created with the Text Tool uses these settings (removed by a single Undo, same as adding)
  > - **Reset** returns to default settings
  > - **Vertical scale** / **Horizontal scale** stretch the letters' height and width (100 % is the font as it is)
  > - **Kerning** is either **Metrics** (font pairs) or a value from the list (−100 to 200) or entered manually (−1000
  >   to 1000, in 1/1000 em), adjusting spacing between all characters accordingly
  > - **Tsume**, **Mojikumi** and **Kinsoku** show in the panel while **Show Asian Text Options** in the Character
  >   panel's menu (≡) is on, as in Encore (on at first in Japanese, off in English)
  > - **Tsume** (0–100%) reduces space around Japanese characters by that percentage of the font's glyph-specific
  >   spacing (measured from outlines): Between kana and kanji, it affects the space after the previous character and
  >   before the next; for full-width punctuation, it affects the open side
  > - **Mojikumi** determines the width of full-width punctuation (、。「」（）etc.): **None**, **Half-width
  >   punctuation** (all), **Half-width punctuation at line ends** (only at line ends), or two full-width spaces (as per
  >   font)
  > - Vertical tightening relies on standard Japanese font spacing (about 10% of full-width)
  > - **Kinsoku** (line breaking rules) determines where paragraph text lines cannot break: **None**, **Strong
  >   kinsoku** (do not start lines with closing brackets, punctuation, small kana, or long vowels; do not end lines
  >   with opening brackets), **Weak kinsoku** (small kana and long vowels may appear at line starts)
  > - The Kinsoku method, chosen in the Character panel's menu (≡) as in Encore, determines how characters that cannot
  >   start a line are handled: **Push In First** (default; if
  >   full-width punctuation fits within half its space, it stays on the previous line; periods/commas/closing brackets
  >   may slightly protrude from line end; if not, move one preceding character to the next line), **Push Out First**
  >   (move one preceding character to the next line; only push in if no break point exists), **Push Out Only** (always
  >   move one preceding character to the next line)
  > - Turning on **Burasagari** (hanging punctuation) in the same menu allows full-width periods/commas (、。，．) that do
  >   not fit to hang outside the line end
  > - DiscCraft does not compress lines to make space, and hanging punctuation is counted in the alignment width
- **Paragraph Text**: Dragging with the Text Tool (Vertical Text Tool) instead of clicking creates text with a box width
  equal to the drag distance (height for vertical), wrapping lines within it.

  > **Details**
  >
  > - The same can be done via Properties **Wrap: At a width**, where you also set the width
  > - Lines break between spaces and Japanese characters according to the **Kinsoku** setting
  > - Manual line breaks are preserved
  > - The box is drawn at the fixed width regardless of content; alignment applies within it
  > - Dragging the white handle on the right edge (bottom for vertical) of a selected text box changes its width
  > - Width can also be changed in Properties
  > - Height can be added to the box by dragging the white handle at the bottom center (right center for vertical,
  >   allowing columns to expand) or setting **Box height** below it
  > - The box is drawn at that height; lines overflowing are not drawn (also on disc). For vertical text, the box is
  >   drawn at its width, columns start from the right edge, and columns exceeding the width are not drawn
  > - If lines overflow, Properties shows "Some of the text does not fit in the box," and a red + appears at the box
  >   corner (Encore's overset text)
  > - Increase the box height, shorten the text, or let the lines go on in another frame: **Object ▸ Thread Text into
  >   New Frame** (beyond Encore) adds an empty frame of the same size to the right of the box (under it when there
  >   is no room), and the lines left out flow into it; drag it where you want it
  > - The frames of a threaded text are one text: editing the text or its formatting in any frame changes it in all of
  >   them, and the lines flow again. Each frame keeps its own place, box size, drop shadow and effects. With a frame
  >   selected, a line joins each frame to the next
  > - Deleting the first frame leaves the text to the next one. **Object ▸ Remove Text Threading** makes every frame a
  >   text of its own with the lines it shows (the last one the rest); a frame the text did not reach goes
  > - A frame the text does not reach is empty: its row in the Layers panel is named **Text** (a text's row has its
  >   first line with something in it)
  > - Only a horizontal text with a box width and height can be threaded, and a frame stays so while it is threaded
- The fourth alignment button **≡** (**Justify last left**) stretches lines from edge to edge for each paragraph, except
  the last line. Japanese characters are spaced between glyphs; non-Japanese word lines are spaced by blanks. The last
  line and text without boxes are left-aligned. Vertical text similarly stretches columns to the box height (the last
  column starts from the top)
- **Window ▸ Styles** (Ctrl+F2) applies predefined appearances to text. Choose a set (built-in **General**, your own
  **User**), select text or a button in the Menu Viewer, and click **Apply** (or double-click the style).

  > **Details**
  >
  > - Styles combine font, size, color, character formatting, and Drop Shadow. For buttons, only character formatting
  >   and shadow change (button text size, color, and font remain those of the menu)
  > - **New** saves the appearance of selected text or button as a style in the User set; **Delete** removes it
  > - Use **Image** / **Text** / **Shape** buttons to choose which styles are listed
  > - Image and Shape styles use Layer Effects and Drop Shadow (DiscCraft-specific **No Effects**, **White Edge**,
  >   **Dark Edge**, **Soft Glow**, **Raised**, **Raised with Shadow**, **Gold**, **Inner Light**) applied to the
  >   selected image or shape
  > - **New** saves the effects of the selected item
- **Layer Effects** for images and shapes: Use **Layer Effects…** in Properties (showing the effect name next to it) to
  add and adjust **Stroke** (outer line), **Outer Glow** and **Inner Glow** (soft light around or inside edges; size, **Spread** and opacity),
  **Bevel** (raised edge lit from a specified angle), and **Color Overlay**. Verify immediately in the Menu Viewer.
  These are drawn as seen on disc menus and exported PSDs. Text Properties also have **Layer Effects…**, and button text
  effects are in the button's **Text** tab. Effects remain attached to text when converting to buttons (**Convert to
  Button**) and vice versa
- **Object ▸ Create Subpicture** (Alt+Ctrl+B) adds a custom subpicture to the selected button (shown as **(=1)
  Subpicture** in the Layers panel), highlighting it with Color Set color 1 instead of text or frames.

  > **Details**
  >
  > - Buttons from PSD-created menus take the shape of the button image (what the button's `(+)` Layer Set shows)
  > - Layer Sets are positioned by location; moved or resized buttons are found by name and stretched to fit the current
  >   button
  > - Other buttons (created in DiscCraft, without images) take the shape of their own text and Video Thumbnail, similar
  >   to how Encore creates `(=1)` layers for text buttons
  > - Buttons with neither remain unchanged
  > - Opening the menu in PhotoCraft (**Edit Menu in PhotoCraft**) includes the subpicture as a hidden `(=1)` layer in
  >   the button's Layer Set in the PSD
- **Edit ▸ Paste as Subpicture** (Shift+Ctrl+V) works for any button. Select an image or shape layer and **Copy** it
  (or **Cut** it), or choose a layer of the menu's PSD with the **Direct Select Tool** and **Copy** it, as in Encore.
  Then select one button and paste.

  > **Details**
  >
  > - The layer's shape becomes the button's subpicture color 1 (shown as **(=1) Subpicture** in the Layers panel; added
  >   to any existing ones)
  > - The button highlights with that shape instead of text or frames
  > - Layer color and opacity are ignored; only the shape is used. Where an image is transparent, the pixels at least a
  >   quarter opaque (64 of 255 or more) make the shape, as in Encore
  > - A layer of a PSD is taken as the menu draws it, including where it was moved or resized with the **Direct Select
  >   Tool**. A hidden layer works too. A PSD layer can go on a button of another menu
  > - The button reaches as far as the layer's pixels that are not fully transparent, as in Encore. A transparent
  >   border around an image does not widen it
  > - The shape goes in the middle of the button, wherever the layer lies, as in Encore (a layer away from the button
  >   works too)
  > - A shape larger than the button expands the button to include it (text and Video Thumbnail remain in place;
  >   parts past the edge of the screen are cut off and unused, as in Encore; the shape is not moved into the screen)
  > - Highlights and remote navigation work on the expanded button
  > - Rotated buttons expand similarly while remaining rotated
  > - Removing the subpicture returns the button to a size fitting its content

![Menu Viewer](../images/en/menus/menu-viewer.png)

![Menu Properties](../images/en/menus/properties-menu.png)

![Layers panel: Groups per button](../images/en/menus/layers.png)

Button properties:

| Item | Description |
|---|---|
| Link | Destination when pressed |
| Override | Destination after the linked item ends; it can switch the audio and subtitle too ([6.5](06-timelines.md#65-end-action-override-remote-menu)) |
| Type | Normal / Chapter / Next / Previous |
| Auto Activate | Button with cursor is activated without pressing Enter |
| Audio / Subtitle | Sound/Subtitle switched to for that button |
| Routing | Where arrow keys move (Automatic / Manual) |
| Transition | Video played before the link destination when button is pressed (becomes a dedicated title on disc, including its audio) |

**View ▸ Show Button Routing** (Ctrl+7) displays a cross-shaped routing diagram. Default routing (up/down/left/right
movement, wrap-around, exclusion of "Next"/"Previous" buttons) and name synchronization are set in
[Preferences ▸ Menu](18-preferences.md#18-preferences) (saved with the project). To draw manually, uncheck
**Automatically Route Buttons** and drag arrows:
[Setting Routing and Numbers Manually](17-advanced.md#173-setting-routing-and-numbers-manually).

<!-- new-page -->
## 9.3 Text and Shapes

- Click with the **Text Tool** (T) or **Vertical Text Tool** (Y) to type. Set font, font style, size, leading, tracking,
  baseline, superscript/subscript, color, and anti-aliasing. **Leading** works like Encore: **Automatic** is 120% of
  size; numeric values (entered or chosen from **▾** 6–72) are pixel distances between baselines (column spacing for
  vertical text)
- **Formatting Some Characters**: Selecting characters in the **Text** field of Properties makes that row and the
  character row in the Character panel (F3) show and set values only for the selected characters (size, color, font, font
  style, bold, italic, underline, strikethrough, uppercase, tracking, baseline). Same as selecting text with the Text
  Tool in Encore and changing it in the Character panel. The **Characters** row shows the selected characters; deselecting via
  **Whole text** applies settings to all characters. Paragraph settings like alignment and leading always apply to the
  whole text. Larger characters increase line height; paragraph text wraps at the set character width (columns by
  character length for vertical). Typed characters inherit the previous character's formatting
- **Characters the Font Lacks** (Japanese in Arial, for example, or Korean or pictographs in a Japanese font) are drawn
  in a font of this computer that has them, in the editor and on the disc; also in button labels. Only characters that
  none of its usual fonts has become boxes, and the Project Check names them ([12](12-check.md#12-checking-the-project))
- **Text Width**: New text and button text are drawn as wide as Encore draws them, so that they keep the font's shape on
  a TV: fitted to the menu's pixel shape (11/10 across on an NTSC 4:3 menu, 33/40 on 16:9, 702/768 on a PAL 4:3 menu,
  702/1024 on 16:9, 1 on an HD Blu-ray). Changing the menu's aspect ratio later leaves the text's width as it is (text
  written on 4:3 looks wider on a TV once the menu is 16:9). Text made in 0.1.0-alpha.30 and earlier keeps its old width
  (1 on 4:3, 3/4 on 16:9)
- Place **Images** and **Shapes** (Rectangle / Rounded Rectangle / Ellipse) from the **Library** using **Place**. You
  can also drag from the Library to the Menu Viewer: Buttons center on the drop position; images and shapes place their
  corner at the drop position (nudged inward if off-screen); backgrounds become the menu background. Manage stacking
  order and visibility/locks in the **Layers** panel (background cannot be moved)
- **Text Items**: Select text in the Menu Viewer and click **Add Item** in the Library to save characters, appearance,
  and box into the **User** set (name is the first line). Listed under the **Text** view. Use **Place** to duplicate
  at original position; dragging to Menu Viewer places top-left at drop point
- **Layer Sets** and **Replacement Layers** (Encore library types with toggleable views): Layer Sets group multiple
  image/shape layers for placement (DiscCraft-specific **Title Band**, **Bottom Band**, **Thin Frame**, **Side Panel**);
  Replacement Layers are placeholders replaced by dropped still images (**Photo 4:3**, **Photo 16:9**, **Round Photo**;
  marked with **(!)** in Layers panel).

  > **Details**
  >
  > - **Place** puts them at drawn position (centered on HD screens) or top-left of drop position (kept within screen),
  >   in one step
  > - To keep your own, select image or shape in Menu Viewer and click **Add Item** (as Replacement Layer if applicable,
  >   else as Layer Set), or use Library panel menu (**≡**) **Add the Menu's Layers as a Layer Set** to group all image
  >   and shape layers of the open menu
  > - Images remember their files; other projects use that asset or import it if missing
- **Your Own Sets**: Use **New Set…** in the Library panel menu (**≡**) (name it; set becomes visible, **Add Item** goes
  there), **Delete Set** (items move to **User** set, not lost), **Rename Set…**. Sets are saved with items in
  `library.json`
- **File Items**: Use **Add Items from Files…** in the panel menu (Encore's Add Item…) to add PSD, PSB, .pcraft, and
  images (PNG, JPEG, BMP, GIF, TIFF, HEIC, AVIF, WebP, TGA) to the current set (files copied to `items/` in Library folder).

  > **Details**
  >
  > - Type determined by file content: PSD with button sets (`(+)`) and other layers is a Menu; PSD with one button set
  >   is a Button; PSD with one group is a Layer Set; PSD with one `(!)` layer is a Replacement Layer; a flat PSD (its
  >   one layer its Background, without a transparency channel, as Photoshop keeps a flat picture) is a Background, as in
  >   Encore: **Set Background** (or a double-click or a drop on the menu) puts it in the open menu; other PSDs (one layer
  >   with a transparency channel too, however opaque) and images are Images (size/name irrelevant)
  > - Menus work like **File ▸ Import ▸ Menu…** for **New Menu** and **Replace** (`(#)` pages preserved); images placed
  >   as image layers
  > - Buttons overlay the button's position on the PSD image, with `(=1)`–`(=3)` layers becoming highlights
  > - Layer Sets place each internal layer as an image layer at its set position (Replacement Layers become one
  >   Replacement Layer)
  > - All retain PSD size (shrunk to fit screen if larger), placed at drop point or screen center
  > - Files copied to `<project>.menus/` when used, so project menus and images remain even if deleted from Library
- **Import Folder…** (DiscCraft only): Creates sets named after folders containing PSDs/images (or subfolders thereof)
  and adds file items (to existing set if name matches). Copies run in background with progress in status bar. Folders
  of menu/button PSDs can be bulk-added to Library
- **Object ▸ Drop Shadow…** (Shift+Ctrl+O), **Flip Horizontal / Flip Vertical** (Alt+Ctrl+H / Alt+Ctrl+V), **Rotate ▸**
  (180°, 90° (Clockwise), 90° (Counterclockwise)). Use Rotate Tool (R) for free angles. The **Drop Shadow** dialog has
  **Shadow color**, **Opacity**, **Angle**, **Distance**, **Size** and **Spread** (how hard the shadow's edge is)
- **Guides**: Enter position with **View ▸ New Guide…** (Shift+Alt+Ctrl+:), manage with **Show Guides** (Ctrl+:), **Snap
  to Guides** (Shift+Ctrl+:), **Lock Guides** (Alt+Ctrl+:), **Clear Guides**. Guides are thin cyan lines, as in Encore,
  running past the menu to the edges of the viewer (the same color when locked). With the **Selection Tool** (V), drag a
  guide by its line (or a pixel either side), on the menu or on the viewer's empty area around it; the **Direct Select
  Tool** (A) and the **Move Tool** (M) pick it up there too, as in Encore. Dropped inside the viewer it stays there, off
  the menu too; dropped outside the viewer it is deleted. Elsewhere on that area, a drag with the **Selection Tool**
  selects the buttons it reaches, as from an empty place of the menu, and one with the **Direct Select Tool** the
  layers it reaches ([9.2](#92-buttons)). **New Guide…** takes a position past the menu too

## 9.4 Colors and Highlights

Set Normal / Selected / Activated colors (highlight frames, text, subpictures) via **Menu ▸ Edit Menu Color Set…**.

> **Details**
>
> - Use **Highlight Groups** to light multiple buttons together. There are two groups, 1 and 2, as in Encore. On a menu
>   made with an earlier version that has a button in Group 3, and only there, the dialog, the highlight rows of
>   Properties and a button's **Highlight:** list show Group 3 too (the menu looks and builds as before)
> - **Menu Default** is one set for the whole project: changed in one menu, it changes in every menu set to it
> - **New…** saves the set to the project under a name, and it is chosen. As in Encore, the **New Color Set** dialog asks
>   for it (**New color set name:**, at first **Copy of** the set shown, such as **Copy of Menu Default**); **OK** is grey
>   while the name is empty, and a name that a set in the list has already (**Automatic** and **Menu Default** too;
>   capital and small letters count as different) shows **The color set name you have entered is already in use.**,
>   whose **OK** brings the dialog back. Names are up to 64 characters. Each set made is one step of **Edit ▸ Undo**, and
>   **Cancel** of the Menu Color Set dialog keeps it. Any menu can choose it from
>   the dialog's **Color Set** list or the **Color Set:** list of its Properties. As in Encore, the menus that choose it
>   share it: its colors changed in one menu (**OK** in the dialog, or the highlight colors of the menu sheet) change in
>   every menu set to it (one step of Undo)
> - **Delete** removes selected set. As in Encore, it asks first (**Delete Color Set**: **Delete the color set
>   “‹name›”?**): **Yes** deletes the set, and the menus set to it go to **Menu Default**, which the dialog then shows;
>   **No** keeps it. A menu that chose a named set in an earlier version keeps a copy of its own (**Custom**)
> - **Export…** writes the set to an Encore color set file (**Color Set Files**, `.cs`), with the name of the set
>   chosen, which Encore reads too; **Import…** reads one (or DiscCraft's own `.dcmenucolors` from earlier versions) and,
>   as in Encore, adds it to the project's sets under the file's name and chooses it. When a set has that name already
>   (or it is **Menu Default** or **Automatic**), the dialog shows the set, and **New Color Set** says **Color set name “‹name›” is already used. Assign a new name
>   for the imported color set.** above the name, at first **Copy of ‹name›**: click **OK** to keep it. Opacities go to
>   the file in Encore's 16 steps, so a set read back has the nearest of them
> - Compare on canvas via **View ▸ Show Normal Subpicture / Show Selected Subpicture / Show Activated Subpicture**
>   (Ctrl+3 / Ctrl+4 / Ctrl+5); **View ▸ Show Menu Image** (Ctrl+2) shows the menu without them again. These four
>   work only while you work in the Menu Viewer, after clicking its canvas (in another panel they are grey, as in Encore)
> - A DVD menu has 16 colors for all its highlights. Each color that shows somewhere counts (a group no button uses, a
>   color no highlight contains, or an opacity of 0% does not). Only when there are more do the most similar ones share
>   one. With two groups there are at most 15 colors with the three normal ones, so they always fit
> - Per-button group selection and transparent highlights are covered in
>   [Setting Highlight Colors Per Button](17-advanced.md#175-setting-highlight-colors-per-button)

## 9.5 Backgrounds and Motion Menus

Set in the menu sheet of Properties (**Basic / Motion / Pop-up**).

- Background is color / image / video asset (not timeline). On a menu that is no PSD's, an image of another shape than the screen is stretched to fill it, so crop a photo to 16:9 or 4:3 first (a PSD keeps its shape and is fitted into the frame, as in an imported menu). On a menu made from a PSD, an image that is no PSD (or a flat PSD, its one layer its Background) takes the place of the PSD's bottom layer, as Encore's **Set Background** does: at its own size and shape in the middle of the PSD (one of its lines one of the PSD's), cut to the PSD and white where it does not reach, with the PSD's other layers and buttons over it; a motion menu loses its video so. When the PSD's bottom layer is no Background (it has a transparency channel, as a layer that is not Photoshop's Background has), the image goes under all the PSD's layers instead, the bottom layer kept over it, and the Layers panel shows it as a locked **Background** layer under them, as Encore adds one. The **Image:** field then shows that image, and **Undo** brings the PSD's own bottom layer back. Video makes it a Motion Menu. The Motion tab's Video and Audio can also be filled by dragging the circle on the left of the field (the pick whip) onto an asset in the Project panel (an asset of the right kind is marked; over anything else the pointer shows a no-entry sign). A button's transition Asset and the Basic tab's Background (a picture or a video) work the same way
- Adding video to PSD-created menus replaces the bottom PSD layer (background); other layers (buttons, text,
  decorations) remain on top. Setting Video to **None** in the Motion tab leaves black in the bottom layer's place, as
  in Encore, with the other layers over it (a video added again takes that place again). A menu set back to **None**
  in an earlier version keeps its PSD background. As in Encore, the Layers panel names that bottom layer
  **Background** and shows it locked (the PSD's Background, without transparency as Photoshop keeps it, is locked
  without a video too, and a bottom layer with transparency is not, whatever its name; the name and lock are only how the
  panel shows it, the PSD stays as it is). When the bottom layer was deleted (one with transparency can be), the video
  takes the place of the layer left at the bottom, which the panel shows so, as in Encore; when only button sets are
  left, the video goes under them all, a locked **Background** of its own. Editing in PhotoCraft or exporting uses
  PSD as-is; reloading keeps video
- On a menu with pages, the background, audio, duration, loops, loop point, motion buttons, aspect ratio, rich color
  highlights and user operations set on one page also go to the pages that had the same setting as that page (in Encore
  all pages are one menu). **End Action** and **Override** are set for each page. The **Color Set** and **Automatically
  Route Buttons** always go to every page ([Menu Pages](#menu-pages))
- **Loop** (how many seconds of the video the menu uses, up to 6 hours; at first as long as the video; past the video's end, as after
  **Replace Asset…** with a shorter video, the menu is black, as in Encore), **Loop #** (how many times it plays), **Loop Point**,
  and for a menu without a video the **Duration** (up to 18 hours, 64,800 seconds; 6 hours with a sound or motion buttons).
  A DVD may not hold all of a long menu ([17.6](17-advanced.md#176-adding-sound-and-motion-to-motion-menus))
- **End Action** (destination on timeout; also via Menu ▸ Set End Action…, or the right-click menu outside the menu's
  buttons) and **Override**. Both can switch the audio and subtitle as they jump, chosen in **Specify Link…**
  ([6.5](06-timelines.md#65-end-action-override-remote-menu))
- Set as Pop-up Menu in **Pop-up** sheet (applies to all pages of that menu), define background timeline / background
  frame (Blu-ray; [16.1](16-bluray.md#161-pop-up-menus))

Use **Menu ▸ Create EffectCraft Composition…** to create an EffectCraft project from menu layers, rendering a movie for
the menu background (Motion Menu). Full details on loops, audio, and hidden layers are in
[Adding Sound and Motion to Motion Menus](17-advanced.md#176-adding-sound-and-motion-to-motion-menus).

## 9.6 Rebuilding in PSD

- **Edit ▸ Edit Menu in PhotoCraft** (Shift+Ctrl+M): Converts menu to layered PSD and opens in PhotoCraft (or default
  app if absent). For PSD-created menus with no text, shape or button text added and no button moved, opens a copy of
  that PSD. As in Encore, what opens is `<name>_temp.psd`; the menu's PSD (your own imported PSD too) is not written to.

  > **Details**
  >
  > - Auto-reloads on save
  > - PSD stored in `<project>.menus/`
  > - As in Encore, each save taken in keeps the version before as `<name>_temp.psd#<n>B.psd` and the saved one as
  >   `<name>_temp.psd#<n>A.psd` (n = 1, 2…). The menu then uses `#<n>A`, which stays as it is when the next edit
  >   writes `_temp.psd` again. An edit closed without a save keeps nothing beside `_temp.psd`, and does not use up a
  >   number. **Edit ▸ Undo** takes a reload back in one step
  > - On update, `(+)` groups are found by button name (renamed groups via Photoshop's retained Layer ID; for PSDs
  >   without IDs, overlapping groups; duplicated groups become new buttons)
  > - Found buttons keep their numbers, links and settings, as in Encore (also when a group moved elsewhere in the
  >   stack); new groups add buttons after them (the lowest first); missing groups delete buttons (the Default button and
  >   the links to buttons follow them)
  > - Menus from PSDs with `(#)` pages reload all pages
- **Menu ▸ Save Menu as File…**: Exports menu as PSD
- In the above two PSDs, text and button text become editable text layers. Retype in Photoshop's Text Tool; font, size,
  color, alignment, paragraph box, angle preserved; Drop Shadow as layer style. DiscCraft-drawn text shows until retyped
  (Photoshop composites text with gamma for text, making edges slightly brighter). Text with other Layer Effects
  (Stroke, Glow, Bevel, Overlay) exported as pixels
- Menus from PSDs or edited in image editors like PhotoCraft retain original PSD layers in the above two PSDs (not
  flattened to single image). DiscCraft additions stack on top; new button text goes into that button's `(+)` set; new
  buttons become new sets. In menus with `(#)` pages, additions go into that page's group. Even if original PSD size
  differs from disc screen (e.g., 1920x1080 PSD for PAL DVD project), PSD exported at its size and layers; DiscCraft
  additions scaled to match. A button moved or resized in DiscCraft takes its `(+)` set's layers to its place and size
  in the PSD (its video frame too, when moved on its own), and a button turned or mirrored turns or mirrors them too
  (the video frame turns by the free angle only), so it stays so when the PSD is read again: the turn is then in the
  PSD's layers, and DiscCraft no longer turns the button. In a PSD with a color profile of its own (Adobe RGB, say),
  DiscCraft additions are written in its colors, so that they look as chosen there and when it is read again (the
  `(=1)`–`(=3)` layers keep their numbers, by which Encore takes a highlight's colors)
- Menus with pages export all pages to one PSD regardless of starting page. First page at top level; subsequent pages in
  `(#) Page 1`, `(#) Page 2`… groups (with their button sets). On reload, each page follows its group; added `(#)`
  groups in editor become new pages. Text and shapes in paged menus are not written to PSD but remain in DiscCraft
  (top-level PSD images appear on all pages; non-button images inside `(#)` do not)
- **Menu ▸ Replace Menu…**: Replaces open menu with PSD design, preserving links by number
- **Menu ▸ Save Menu as Template…** (Ctrl+Alt+M): Saves to Library's **User** set

## 9.7 User Operations

Set operations allowed/disallowed via remote during playback in **Menu ▸ Set Menu User Operations…**, **Timeline ▸ Set
Timeline User Operations…** (the timeline open in the viewer) and **File ▸ Set Disc User Operations…** (DVD has 25 types of User Operations; Blu-ray uses UO Mask).
As in Encore, the properties of a pop-up menu have no **User Operations:** row; operations set before stay and are
built (on a DVD a pop-up menu is an ordinary menu).

In the Project Preview too, the buttons and keys of the operations the disc prohibits (the next and previous chapter, stop,
pause, the Title and Menu keys, selecting buttons and so on) do nothing.
