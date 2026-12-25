# Networks

**Use it to**: let containers talk to each other. For example, to let a web server find its database as `db`, put both on the same network.

![Networks screen](shots/networks.png)

- `bridge`, `host` and `none` are **built-in networks** every engine has. They can't be removed and you can usually ignore them.
- Containers brought up with Compose create and use their own network automatically.

## Everyday tasks

- **Create**: press **Create network**, type a name and press **Create**. Subnet and gateway can stay empty. **Block external access** keeps its containers off the internet.
- **Connect or disconnect containers**: press the **⇄ (Manage connections)** button on a row, then **Connect** or **Disconnect** for each container. Only containers of the same engine (wslc, or the same Docker) can be connected.
- **Connect when running**: type the name under **Resources & network → Network** in the [run dialog](help:images).
- **Remove**: only possible when no container is connected.
- **Prune unused** removes networks with no containers.
