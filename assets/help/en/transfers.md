# File transfers

**Use it to**: put Windows files into a container, or get files (settings, logs, results) out of one.

## Files window

Open it with **Files** in a [container's](help:containers) details. Windows is on the left, the container on the right.

![Files window](shots/files.png)

- **Moving around**: double-click a folder or press Enter; Backspace or the ↑ button takes you up a level. Click an empty part of the path bar to type a path.
- **Preview**: double-click a file on the container side, or press Enter, to read it without changing it. Only the first 256 KiB is shown, and files that aren't text (programs, archives and so on) aren't shown. Nothing is copied to Windows or opened with a Windows program, so it isn't recorded either. To change the file, download it, edit it and upload it again.
- **Copying**: select files and press the **→** button (upload: Windows → container) or the **←** button (download: container → Windows) in the middle; point at a button to see what it does, or drag them across. Hold Ctrl or Shift to select several.
- **Same name on the other side**: a dialog asks which files to replace. It shows both sizes and dates and highlights the newer file; untick any file you don't want replaced.
- Dropping a folder from Explorer onto the left pane opens that folder (nothing is copied).
- Folders Linux creates on the fly, such as `/proc` and `/sys`, can't be downloaded.
- The container must be running to look inside.

## File transfers screen

**File transfers** in the menu lists what you copied (the last 500).

![File transfers screen](shots/transfers.png)

- Filter by **Sent / Received / Failed**. Select a row to see each file's result below (replaced, skipped, why it failed).
- A transfer in progress can be stopped with **Cancel** (in the bar at the bottom of the files window, or by selecting it on this page). The current copy stops and the rest isn't sent; finished items are kept. A new file that was being downloaded is removed, but if it was replacing a file or merging into a folder, that may be left mixed. Image tar saves and exports only create the file once it's complete, so cancelling leaves no half-written file.
- For failed or cancelled transfers, **Try again** opens the files window with the failed files already selected; check them and send again.
- Saving images to tar files and loading them are recorded here too.
