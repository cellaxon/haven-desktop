# Usage

**Use it to**: find out what takes up disk space and clean up when you're running low.

![Usage screen](shots/usage.png)

## Session disk

All wslc containers, images and volumes live in one disk file (`storage.vhdx`).

- The large number is how much space the file takes on Windows; the number beside it is the limit. The bar shows how full its drive (C: or another) is.
- **Measure session usage** measures how much is actually used inside the file.
- **Open folder** shows the disk file in Explorer.
- Removing images inside doesn't shrink the Windows file right away (the free space is reused later).

## Disk contents

How many wslc images, containers and volumes there are and their sizes. **Open** jumps to that screen.

**Choose what to clean up** lets you pick among stopped containers, untagged images and unused images. It lists what will be removed before doing anything.

## Session resources

The CPUs, memory limit, disk limit and idle shutdown time for the environment wslc runs containers in. If unsure, leave them empty (wslc defaults). They take effect after **Save settings** and a session restart.
