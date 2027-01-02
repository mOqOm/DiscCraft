# 10. Building the Navigation

[Contents](README.md) · Previous: [9. Making Menus](09-menus.md#9-making-menus) · Next: [11. Subtitles](11-subtitles.md#11-subtitles)

> **In this chapter**
>
> - Decide what plays first when the disc is inserted
> - Connect destinations for buttons and after playback ends, and view the whole structure in the Flowchart panel

## 10.1 First Play and Title Button

The **First Play** is what runs first when you insert the disc, and the **Title Button** is where it goes when you press
the title button. The first timeline or menu you create, whichever comes first, becomes the First Play, and the first menu (not a pop-up menu) the
Title Button, each while it is not set. To change them, right-click an
item in the Project panel and choose **Set as First Play** (**Clear First Play** on the First
Play item's right-click takes it off) (for the Title Button, specify it in
Properties). In the Flowchart panel, you can also drag the disc onto the item's box. As in Encore, the Title Button goes
to a menu or one of its buttons, a timeline (from its start), a slideshow, a playlist or a whole chapter playlist, or it
stops playback (**Stop**); it cannot go to a chapter (as in Encore, the field's ▶ lists each timeline's chapters but
takes none of them, and a pick whip onto a chapter marker sets nothing: the timeline's row in **Specify Link…** or its
box in the Flowchart sets its start), an item of a chapter playlist
([8.2](08-playlists.md#82-chapter-playlist)), the **Last menu** or **Resume**. While the Title Button is not set, that button of the remote
goes to the first menu (on a disc without menus it does nothing, and playback goes on). The disc's **Override** is where to go
after the title the First Play plays; as in Encore, when the First Play shows a menu that ends with a title (a
**Duration:** without **Still**, or a motion menu's **Loop #:** other than **Infinite**), it is where that menu goes in
place of its end action, when the disc has just started (shown again later, the menu goes to its end action). The
Title Button and the disc's **Override** can also switch the audio and subtitle, chosen in **Specify Link…**
([6.5](06-timelines.md#65-end-action-override-remote-menu)).

As in Encore, the First Play and the disc's **Override** cannot go to the **Last menu**: no menu has played yet when the
disc starts. It is grey in the field's list, its ▶ (where **Paste** does not take it either) and **Specify Link…**, and
resting the pointer on it says **No menu has played yet when the disc starts, so there is no last menu to go back to**.
A project that has it set already keeps it, shown in the field, and builds as before.

Below the Title Button, the disc's **Main Timeline:** names the main title, as in Encore: the first timeline you create
until you choose another timeline or a whole chapter playlist (with the pick whip, the ▶, which lists each timeline's
chapters and each chapter playlist's items but sets the whole timeline or list, or **Specify Link…**; it cannot be
cleared). On a DVD the main timeline is title 1 and the other titles follow in their order (its title set keeps its
place); a chapter playlist, and the main timeline on a Blu-ray, change no title's number. When you delete it, the
title the First Play plays becomes the main timeline.

## 10.2 Flowchart

**Window ▸ Flowchart** (F5). It has the same layout and appearance as Encore, spreading out like a tree to the right
from the disc.

![Flowchart](../images/en/navigation/flowchart.png)

- The disc is on the left. **First Play** points to the first item, links from each item go to the column on their
  right, arranged in button order. **One box per link**: a link to an item already shown (a second button to the same
  timeline, or a title returning to a menu) goes into a faint copy of that item, so lines do not fold back. Boxes are
  placed at the same height as the buttons or End Actions from which links originate; if there is no space, they go
  below the previous box.
- Boxes show an image of the item (for timelines, the poster frame of Chapter 1; for Chapter Playlists, the first item;
  for Playlists, the first item's image), enclosed in a colored border indicating the type, with a type icon in the
  top-left and **where links enter** in the top-right: **C** Chapter (the image is also that chapter's frame), **B**
  Button entering a menu (if the link does not specify a button, it is the Default button), **A** / **S** Audio Track
  and Subtitle selected by the link. Menus list buttons below, page by page (**Page 0**, **Page 1**...). Buttons display
  text; if there is no text, they show the name (buttons from menus imported from Blu-ray show the name of what plays).
- Link arrows are located about two-thirds along the line. Clicking a box selects that item; clicking a button row
  selects that button (the row dims and links turn blue). Double-clicking opens it in the viewer (for menus, it opens
  with the button receiving the link selected; a timeline and a slideshow with the Monitor in front, as in Encore).
- Clicking a button row realigns the destination box to the same height as the row (previous boxes move up, following
  boxes move down); clicking a box brings the source link row to the same height. The clicked element does not move on
  screen. This arrangement remains until you click something else.
- Items unreachable from the disc (not linked from anywhere, or only from the Title Button) appear in the **Tray** at
  the bottom, sorted by type and then by name. Dragging to a timeline, slideshow, or playlist sets it as that item's End
  Action; dragging to the disc sets it as First Play.
- Use the slider between the Flowchart and the Tray to zoom from 100% (the size when opened) down to 10%. The small and
  large icons at the ends zoom out or in by 10% per click. Boxes moved manually also shrink with the rest, while the
  Tray size remains unchanged.
- With the **Move Tool**, you can drag boxes to move them. Use **Auto Layout** / **Auto Layout All** to return to the
  original arrangement.
- With other tools, dragging a box onto another box sets the End Action of the dragged item to that item (dropping a
  menu on a timeline sets it as the timeline's End Action; dropping on the disc sets it as First Play). Dropping the
  disc on a box makes that item the First Play. Dropping a timeline onto a button row in a menu makes that button its
  End Action (dropping the disc there starts the disc at that button). The box you press is selected (Properties shows
  it) and stays where it is, a line runs from the right end of its name to the pointer (over a box it does not link
  to, the pointer shows a no-entry sign), and its name shows beside the pointer. After the drop, the box you pressed stays put on the screen, and the new link's
  target lines up level with where the link leaves. Dropping an item from the Tray into empty space
  places it there with its links (using **Auto Layout** on that box returns it to the Tray). If linked from somewhere,
  it enters the tree next to that link.
- Dragging from a button row or the right edge of a box's name onto a menu, timeline, slideshow, or playlist (a faint
  copy is also acceptable) creates a link (the box being linked turns gold when dropped). The pick whip in the
  Properties panel can also be dropped onto boxes.
- A box's right-click offers **Open** / **Auto Layout** / **Specify Link…** / **Preview from Here**, and on a menu's box
  **Show Buttons** and **Edit Menu in PhotoCraft** too, as in Encore (renaming, First Play and deleting are in the
  Project panel). The disc's box offers **Project Settings…** / **Check Project…** / **Build…** (which brings the Build
  panel forward) / **Specify Link…** / **Preview**, and an item in the Tray **Open** / **New** / **Import** (those of a
  right-click on an empty part), as in Encore. **Specify Link…** opens the **Specify Link** dialog for the disc's First
  Play, or for the item's End Action. Turning off **Show Buttons** on a menu's box folds up its button rows. As in Encore, the right-click also
  selects the box (the disc's box selects the disc, and Properties shows it). A button row's right-click selects that
  button and offers the menu's rows without **Show Buttons**; its **Specify Link…** is for the button's link. **Open**
  brings the item's viewer forward, also when the item is selected already (a button row's: the menu, with that button
  selected; a timeline's and a slideshow's with the Monitor in front)
- Hovering the pointer over a box shows the full name and the destination of any End Action hidden by lines (Stop, Last
  Menu).
- **Show All Thumbnails** displays images in the boxes. Turning this off leaves only names in the boxes (images
  remain in the Tray). It is in the menu of a right-click on an empty part of the Flowchart, along with **Auto Layout
  All**, **New**, **Import**, and **Preview**, and in the panel's **≡** menu.

Reading the entire disc as pages (First Play, menus returning to higher levels, unlinked items) is described in
[Using the Flowchart as a Disc Map](17-advanced.md#178-using-the-flowchart-as-a-disc-map).

## 10.3 Types of Links

| Location | What is determined |
|---|---|
| Button | Link (destination when pressed), Override (destination after the linked item ends), Route (arrow key movement) |
| Timeline, slideshow | End Action, Override, Remote Menu |
| Menu | End Action (destination on timeout), Override, Duration |
| Disc | Override (default destination for the disc) |
