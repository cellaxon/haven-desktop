# Images and running

**Use it to**: download new programs and run them as containers. What an image is: see [Key ideas](help:concepts).

![Images screen](shots/images.png)

## Downloading an image

1. Type a name in **Image to pull**, for example `nginx:1.27` or `postgres:17-alpine`. Registry websites such as Docker Hub list the names.
2. Press **Pull**. When the download finishes, it appears in the list and you get a notification.
3. With Docker Engine turned on too, **Create in** chooses wslc or Docker.

## Reading the list

- **Image**: name and tag (version). "Untagged" is an older image that lost its name when a newer version arrived; it's usually safe to remove.
- **Size**, **Created** and **Used by** (how many containers were made from it).
- Row buttons: **Inspect** (raw information), **History** (the steps that built it), **▶ Run**, **Tag** (give it another name), **Remove**.
- Select a row to see **Push to registry** and **Save as tar** (keep or move it as a file) above the list.

## Running it as a container

**▶ (Run)** on a row opens the run dialog. Usually a name and a port are all you need.

![Run dialog](shots/run.png)

| Field | How to fill it | Example |
|---|---|---|
| Container name | Something easy to recognize. Leave empty to have one generated | `my-web` |
| Ports | `Windows number:container number`, one per line | `8080:80` |
| Environment variables | `NAME=value`, one per line. The image's description says which ones it needs | `POSTGRES_PASSWORD=secret` |
| Volumes | `volume-name:path-in-container` or `Windows-folder:path-in-container` | `web-data:/usr/share/nginx/html` |
| Command | Usually empty (runs the image's default command) | |
| Restart policy | **Always** starts the container again whenever it stops. With wslc 3.1.0 or later, or a Docker engine, you can also choose **Unless stopped** (until you stop it yourself) and **On failure** (only when it ends with an error) | |
| Remove when it exits | Turn on for throw-away containers | |

- Switch to **Resources & network** for network, memory and CPU limits or GPUs, and **Advanced** for working folder, user, health check and more. Use them only when needed.
- If something is wrong, the dialog stays open and says what to fix.

## More

- **Build** makes an image from a folder with a Dockerfile (a recipe for an image). For developers.
- **Check for updates** looks for newer versions of your images on their registries. Changed ones can be pulled right away.
- **More**: load a saved tar file, import exported container files, and registry sign-in (for private images).
- **Prune unused images** removes untagged images by default; with the option on, it also removes images no container uses.
