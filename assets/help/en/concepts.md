# Key ideas

The few words you need, explained plainly for anyone new to containers.

## The big picture

![How it fits together](shots/overview.png)

- **Haven Desktop** is the window with the buttons. The real work is done behind it by **wslc** (or Docker Engine). The app turns your clicks into commands and shows you the results.
- Containers run inside a small Linux that lives in Windows (**WSL**), so you can use Linux programs without installing them on Windows.
- A web server inside a container reaches your Windows browser through a **port**.

## Images and containers

![Images and containers](shots/image-container.png)

| Word | In plain terms | Example |
|---|---|---|
| **Image** | A **blueprint** holding a program and everything it needs to run. Once built, it doesn't change. | `nginx:1.27` (web server), `postgres:17` (database) |
| **Container** | A **running box** made from a blueprint. One image can make many containers, and they don't affect each other. | `my-web`, `my-db` |
| **Registry** | A **warehouse** where images are published and downloaded. Docker Hub is the best known. | `docker.io` |
| **Tag** | The version after the `:` in an image name. Leave it out and you get `latest`. | `1.27` in `nginx:1.27` |

An image that a container still uses can't be removed unless you choose to force it, so you won't remove one by mistake.

## Container states

![Container states](shots/lifecycle.png)

- **Running**: the program is working.
- **Paused**: frozen for a moment. Memory stays as it was and the CPU rests; **Resume** carries on exactly where it stopped.
- **Stopped**: the program has ended, because you stopped it, because it finished its job, or because of an error. Files inside the container are kept, so **Start** brings it back.
- **Remove**: the container and any files changed inside it are gone. The image and any [volumes](help:volumes) stay.

> Removing a container also removes data saved inside it. Keep anything long-lived in a **volume**.

## Other words you'll see

| Word | In plain terms |
|---|---|
| **Volume** | A **data box** outside the container. It survives when the container is removed and can be attached to a new one. |
| **Port** | A **door number** into the program in a container. `8080:80` means "what arrives at door 8080 on Windows goes to door 80 in the container". |
| **Network** | An **internal phone line** that lets containers find each other by name. |
| **Logs** | The **diary** a program writes as it runs. When something fails, the reason is often there. |
| **Environment variables** | **Settings** handed to a container when it starts (a password, a time zone), written as `NAME=value`. |
| **Session** | The small Linux environment wslc keeps running for containers. All wslc containers, images and volumes live in its disk file. |
| **Compose** | A way to write several containers (say, a website and its database) in one file and start or remove them together. |
| **Prune (clean up)** | Removing everything nothing uses (stopped containers, untagged images, ...) in one go. |

Now try it yourself in [Tutorials](help:tutorial).
