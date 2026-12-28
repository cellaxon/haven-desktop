# Getting started

CELLAXON Haven Desktop lets you manage **containers** with a few clicks instead of typing commands. Tasks you would normally do at a command prompt become lists and buttons.

New to containers? Read [Key ideas](help:concepts) first, then start a small web server in [Tutorials](help:tutorial). Ten minutes is enough to get the hang of it.

## What you can do with it

- Download ready-made programs (web servers, databases and more) and run them without installing anything
- Stop, restart and remove running programs
- Read what a program reports (its logs) and copy files in and out
- See how much disk space is used and clean up what nothing needs

## What you need

- Windows 10 (version 2004) or later with **WSL** (the Windows feature that runs Linux)
- **wslc** 3.0.5 or later, Microsoft's container tool. Without it the app shows a setup guide.
- (Optional) **Docker Engine** installed in a WSL Linux distribution. If you already use it, turn it on in [Settings](help:settings) to see it here too.

## Finding your way

Pick a screen in the menu on the left. The numbers are counts (for containers, "running/total").

| Screen | Open it to |
|---|---|
| [Containers](help:containers) | See running programs and start or stop them |
| [Images](help:images) | Download new programs and run them |
| [Volumes](help:volumes) | Keep data that must not be lost |
| [Networks](help:networks) | Let containers talk to each other |
| [Ports](help:ports) | Open a running web server in your browser |
| [Activity](help:activity) | See when things started and stopped |
| [File transfers](help:transfers) | Review files you copied in or out |
| [Usage](help:usage) | Check disk space and clean up |
| [Settings](help:settings) | Change theme, language, notifications and more |

## Opening help

- The **?** button at the top right of each screen, or the **F1** key, opens help for that screen.
- You can also right-click the app icon in the notification area (at the right end of the taskbar) and choose **Help**.
- Stuck? See [Troubleshooting](help:troubleshooting).

## Nothing happens by accident

- Anything that can't be undone, such as removing, asks you first. Nothing is removed until you press the red button in the confirmation dialog.
- Cleanup only removes what nothing uses, and lists it first.
- Secret values such as passwords stay hidden until you press **Show values**.
