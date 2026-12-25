# Tutorials

Follow these from start to finish to learn the basics. You need an internet connection; the example image is a few tens of MB.

## 1. Run your first web server (about 5 minutes)

Download the popular **nginx** web server, run it, open it in your browser, then tidy up.

**① Download the image**

1. Open **Images** in the menu on the left.
2. Type `nginx:1.27` in **Image to pull** at the top and press **Pull**.
3. When the download finishes, `nginx:1.27` appears in the list.

![Images screen](shots/images.png)

**② Run it as a container**

1. Press the **▶ (Run)** button on the `nginx:1.27` row.
2. Type `my-web` as the **Container name** (leave it empty to have one generated).
3. Type `8080:80` in **Ports**. This forwards connections on port 8080 in Windows to port 80 in the container.
4. Press **Run**.

![Run dialog](shots/run.png)

**③ Open it in your browser**

1. Open **Ports** in the menu.
2. Under `my-web`, press **Open in browser** on the `localhost:8080` row.
3. If you see "Welcome to nginx!", it worked.

![Ports screen](shots/ports.png)

**④ Read its logs**

1. On the **Containers** screen, click the name `my-web`; its details open on the right.
2. Open the **Logs** tab. Each visit from your browser shows up as a line.
3. Refresh the browser and a new line appears right away (while **Follow** is on).

![Container details](shots/container-detail.png)

**⑤ Stop and remove it**

1. In the container list, press **■ (Stop)** on the `my-web` row. Its state changes to Stopped.
2. Press the **trash (Remove)** button on the same row, then the red **Remove** button in the confirmation dialog.
3. The `nginx:1.27` image stays, so next time you can skip straight to step ②.

## 2. Put your own file into a container and get it back (about 3 minutes)

Do this before removing `my-web` in tutorial 1 (or run it again with step ②).

1. In Notepad on Windows, create a file named `index.html` containing `<h1>Hello</h1>` and save it.
2. In the `my-web` details press **Files**. A window opens with Windows on the left and the container on the right.
3. Click an empty part of the path bar on the right, type `/usr/share/nginx/html` and press Enter.
4. On the left, go to the folder with your `index.html`, select it and press the **→** (upload) button in the middle.
5. A dialog asks whether to replace the file with the same name that's already there. Make sure it's ticked and press **Upload 1**.
6. Refresh `localhost:8080` in your browser and you'll see "Hello".

![Files window](shots/files.png)

To get a file out, select it on the right and press the **←** (download) button in the middle. Every transfer is recorded on the [File transfers](help:transfers) screen.

## 3. Keep data in a volume (about 3 minutes)

The file you added in tutorial 2 disappears when the container is removed. To keep it, use a **volume**.

1. Open **Volumes** in the menu, press **Create volume**, name it `web-data` and press **Create**.
2. On **Images**, press **▶ (Run)** on `nginx:1.27`: name `my-web2`, port `8081:80`, and and `web-data:/usr/share/nginx/html` in **Volumes**, then run it.
3. As in tutorial 2, upload an `index.html` to `/usr/share/nginx/html` through the files window.
4. Now remove `my-web2` and create `my-web3` the same way (port `8082:80`, same volume). `localhost:8082` shows the page you uploaded, because the data lives in the volume.

![Volumes screen](shots/volumes.png)

When you're done, remove the practice containers and the `web-data` volume. A volume can only be removed once no container uses it.

## What next

- Each screen in detail: [Containers](help:containers), [Images and running](help:images)
- If you get stuck: [Troubleshooting](help:troubleshooting)
