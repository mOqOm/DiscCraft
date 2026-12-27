# 8. Playlists and Chapter Playlists

[Contents](README.md) · Previous: [7. Making Slideshows](07-slideshows.md#7-making-slideshows) · Next: [9. Making Menus](09-menus.md#9-making-menus)

> **In this chapter**
>
> - Play several titles in sequence (Playlist)
> - Play chapters in any order you like (Chapter Playlist)
> - Create a menu for selecting chapters

## 8.1 Playlist

Choose **File ▸ New ▸ Playlist**, give it a name, and drag items (timelines, slideshows) into the Properties panel. You
can move items up or down, delete them, or double-click to open them. Buttons in menus can link to playlists.

As in Encore, **Specify Link…** in the ▶ beside the list adds an item in the **Specify Link…** dialog, where **Audio:**
and **Subtitle:** choose the tracks to switch to before that item plays. As in Encore, the list does not show them:
hold the pointer over the item to see them in its tip, such as "A2, S3". To change them, delete the item and add it
again.

As in Encore, an item can also play a timeline from one of its chapters, or a chapter playlist from one of its items.
In the ▶'s **Specify Link**, a timeline opens onto its chapters and a chapter playlist onto the whole list and its
items; the **Specify Link…** dialog lists them too. The list shows such an item as "name:Chapter 3". The disc plays
the title from there, then the next item. An item of a **Random** or **Shuffle** chapter playlist plays the list as it
does (as Encore's Blu-ray). The item follows its chapter or item when you add or move chapters or items; when you
delete that chapter or item, the playlist's item goes too, with the audio and subtitle it chose. So it does when you
delete the timeline, slideshow or chapter playlist itself (deleting a timeline deletes its chapter playlists too, as in
Encore), and **Edit ▸ Undo** puts the items back. Renaming an item keeps it in the playlist.

![Playlist properties](../images/en/playlists/properties-playlist.png)

While a playlist plays, the end of each timeline or slideshow leads to the next item, not to its own end action. After
the last item comes the playlist's end action (or the destination of the **Override**, when the link to the playlist has
one). The viewer can press the remote's Menu button on the way: a **Resume** button goes back to the title, and the
playlist goes on with its next item. Choosing another title from the menu ends the playlist.

## 8.2 Chapter Playlist

Select a timeline and choose **Timeline ▸ New Chapter Playlist**. This creates a list of the chapters from the selected
timeline in the order they will play (allowing you to watch extras in any order).

![Chapter Playlist viewer](../images/en/playlists/chapter-playlist.png)

- You can choose **Sequential / Random / Shuffle** (Random and Shuffle are also supported on Blu-ray)
- Select chapters in the left table of the Chapter Playlist viewer (chapters from the master timeline) and click **Add
  →** (double-clicking adds one). Use **Shift+Click** to select a range, or **Ctrl+Click** to add or remove items one by
  one. Press **Ctrl+A** over the table to select all. Items are added in chapter number order, and Undo reverts the
  entire action at once. Select items in the right table and click **Remove** (double-clicking also removes them). Use
  **Up / Down** to reorder.
- You can change the link target of an item or include chapters from a different timeline.
- You can preview in the Chapter Playlist viewer.
- As in Encore, a link can go to the whole chapter playlist or to one of its items. In a link field's ▶ the chapter
  playlist opens onto the whole list followed by its items, each by its chapter's name; the field's list and
  **Specify Link…** show the items as "name: 2. Chapter 3". The field then shows "name:Chapter 3". The disc plays from
  that item to the end of the list, then the list's end action. Such a link follows its item when you add, move or
  remove items (a link to a removed item is no longer set). A **Random** or **Shuffle** list plays as it does whatever the
  item (as Encore's Blu-ray). The **Title Button** takes the whole list only, as in Encore
  ([10.1](10-navigation.md#101-first-play-and-title-button)).

<!-- new-page -->
## 8.3 Chapter Index

**Menu ▸ Create Chapter Index** creates a menu with buttons arranged for each chapter.

![Menu created with Chapter Index](../images/en/menus/chapter-index.png)

- If the menu open in the viewer already has chapter buttons, assign the remaining chapters following the linked buttons
  (in this case, at least one chapter button must be linked to a timeline, or you cannot create it).
- Otherwise, create a menu with buttons arranged for each chapter of the selected timeline (DiscCraft specific). As a menu made
  with **New Menu**, it becomes the Title Button and the First Play while they are not set.
- **Create Multi-Page Chapter Index** splits the content into pages of 6 buttons and adds **Previous / Next** buttons.
- The Library presets **Chapter Pages** (text buttons) and **Scene Pages** (video thumbnail buttons) are templates for
  multi-page chapter indexes with six chapter buttons and **Previous / Main Menu / Next** buttons (DiscCraft specific).
  Create a new menu, link the first chapter button to a timeline, and use **Create Multi-Page Chapter Index** to
  generate the pages. The layout scales to fit the disc screen, so it works for both SD (4:3 / 16:9) and HD.
- If the menu open in the viewer has chapter buttons, **Create Multi-Page Chapter Index** uses that menu as the template
  for all pages. Fill the menu as described above. For any missing buttons, add more pages from the same menu (the menu
  itself is page 0, followed by page 1, page 2…), assigning the chapters that continue from the previous page. Buttons
  of type **Next** link to the next page, and buttons of type **Previous** link to the previous page. What a page has
  no use for stops being a button and is hidden, as in Encore: chapter buttons after the last chapter, **Next** on the
  last page, and **Previous** on the first page (any **Previous / Next** buttons that are already linked elsewhere, such
  as to the Main Menu, stay). A button's text becomes a text with its eye off in the Layers panel, and a PSD button
  a layer set with its eye off; the eye shows them again.
- After adding or deleting chapters, use **Create Multi-Page Chapter Index** again on the first page to bring the pages
  up to date. The pages that exist are used again and keep your changes; the last page gets its missing buttons back,
  pages are added when there are more chapters, and pages left without a chapter are removed.
- The maximum number of chapter buttons per page is 18.
