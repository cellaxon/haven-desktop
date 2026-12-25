# Settings

**Use it to**: change how the app looks, its language and notifications, or check versions and diagnostic logs.

![Settings screen](shots/settings.png)

Pick a section on the left.

## General

- **Theme**: the button opens the theme menu. The **Theme** button at the bottom of the sidebar opens the same menu. Both show the current theme's swatches (background, accent and running colors) and its name.
  - **Follow system**: uses **Default Light** or **Default Dark** to match the Windows light or dark setting. This is the setting after installation.
  - **Light**: Default Light, GitHub Light, Solarized Light, Catppuccin Latte, Ayu Light
  - **Dark**: Default Dark, GitHub Dark, Solarized Dark, Catppuccin Mocha, One Dark Pro, Dracula, Nord, Tokyo Night, Night Owl, Gruvbox Dark

  Apart from the default themes, the colors come from MIT-licensed VS Code color themes, slightly adjusted to keep text readable (sources are in the third-party notices under Diagnostics). The terminal stays dark in light themes and uses the dark colors of the same theme.
- **Language**: system, 한국어 or English. Restart the app to apply it everywhere.

## Background

- **Hide to the notification area (tray) when the window is closed**: with this on, closing the window keeps the app running as an icon at the right end of the taskbar, so it keeps monitoring your containers. To quit completely, right-click that icon and choose **Quit**.
- **Start at Windows sign-in (in the tray, no window)**: the app starts in the notification area, without a window, when you sign in to Windows.
- **Windows notifications** while the window isn't in front: when a container turns unhealthy or ends unexpectedly, and when jobs such as image downloads finish.

## Containers

- **Refresh interval (sec)**: how often the list is reread when the live connection drops (seconds). Rarely needs changing.
- **Group label keys**: the label "Group by project" uses. Usually leave as is.
- Press **Apply settings** at the bottom of the screen after changing them.

## Terminal

Shell, font, font size, line height, scrollback lines and cursor shape for container terminal windows, with a live preview below. Font and cursor apply as soon as you pick them; the rest change when you press **Apply settings** at the bottom of the screen.

## Docker engines

If you already use Docker Engine in a WSL Linux distribution, its containers can show up here too. Turn on each distribution's switch; the first time, press **Check** to see whether Docker is installed. Docker Desktop isn't supported, and the app never installs or changes Docker.

## wslc and sessions

WSL, wslc and Windows versions, where the wslc settings file is, and running sessions. **End** on a session stops every container in it, so it asks first.

## Diagnostics

App version, the diagnostic log (for investigating problems) and third-party notices (open source used in the app). When reporting a problem, use **Make a copy to send** to create a log file with your user name, folders and computer name masked.
