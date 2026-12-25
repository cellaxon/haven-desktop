# Ports

**Use it to**: open a running container, such as a web server, in your browser or another program.

![Ports screen](shots/ports.png)

Every **address** that running containers open towards Windows, grouped by container.

- Something like `localhost:8080` on the left is the address you open on Windows; `→ container 80/tcp` on the right is the number inside the container it leads to.
- **Open in browser** works right away for web servers.
- **Copy address**: programs such as databases can't be opened in a browser. Copy the address and paste it into that program's own client.

## No port listed?

- If **Ports** was left empty when the container was run, nothing was opened. Use **⋯ → Recreate with the same settings** in the details to add one.
- Stopped containers aren't listed here.
- If it won't open, see "It doesn't open in my browser" in [Troubleshooting](help:troubleshooting).
