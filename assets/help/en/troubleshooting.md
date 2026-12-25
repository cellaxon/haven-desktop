# Troubleshooting

Common situations and what to do. If nothing here helps, see "Reporting a problem" at the end.

## The app only shows a setup guide

wslc isn't installed, WSL is off, or the version is too old.

1. Press **Setup guide** on that screen and install WSL and wslc as Microsoft describes.
2. When done, press **Check again**. There's no need to restart the app.
3. On a work PC, an administrator may have blocked WSL. Ask them.

## A container stops right after it starts

A container stops when the program inside ends. The reason is usually in its **logs**.

1. Click the container's name to open its details and look at the **Logs** tab. The last few lines often explain the error.
2. The exit code in the **Status** column is another clue.
   - **Code 0**: it finished its job without errors. That's normal for programs that run once.
   - **Code 1 or another number**: it ended with an error. Check the logs; a missing **environment variable** (such as a database password) is a common cause.
   - **Code 137**: it was killed, or ran out of memory.
3. To fix the settings and try again, use **⋯ → Recreate with the same settings** in the details.

## It doesn't open in my browser

1. Check that the container is **running**. Stopped containers don't appear on the [Ports](help:ports) screen.
2. Check the port order: `Windows number:container number`. For nginx that's `8080:80`, not `80:8080`. The container's number is in the image's description (on Docker Hub, for example).
3. If another program already uses the same Windows number, running fails. Try another one, such as `8081:80`.
4. Programs that aren't web servers (databases, for example) can't be opened in a browser. Copy the address and paste it into that program's own client.

## Pulling an image fails

- Check the name and tag for typos (`nginx`, not `ngnix`).
- Check your internet connection and any company proxy.
- Private images need **Images → More → Registry sign-in** first.

## It says it can't remove something

- **Image**: containers made from it must be removed first, or tick **Force remove even if containers use it** in the confirmation dialog.
- **Volume**: remove the containers that use it first.
- **Network**: `bridge`, `host` and `none` are built in and can't be removed. For networks you created, disconnect their containers first.

## I'm running out of disk space

1. See what takes the space on the [Usage](help:usage) screen.
2. **Choose what to clean up** removes stopped containers, untagged images and unused images, showing the list first.
3. The session disk file on Windows doesn't shrink right away when things are removed inside it; wslc can't compact it yet.

## My Docker containers don't show up

In [Settings](help:settings) → **Docker engines**, turn on the switch for that Linux distribution. The first time, press **Check** to see whether Docker is installed. Docker Desktop isn't supported.

## Reporting a problem

If something looks wrong or you get an error, let us know.

1. In [Settings](help:settings) → **Diagnostics**, press **Make a copy to send**. It creates a log file with your user name, folders and computer name masked.
2. Send that file along with what you were doing and what happened.
