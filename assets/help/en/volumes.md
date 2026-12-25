# Volumes

**Use it to**: keep data that must survive when a container is removed (database files, uploads and so on).

![Volumes screen](shots/volumes.png)

Files saved inside a container disappear when the container is removed. A **volume** is a box outside the container: remove the container, attach the same volume to a new one, and the data is still there. Try it in [tutorial 3](help:tutorial).

## Everyday tasks

- **Create**: press **Create volume**, type a name and press **Create**. Leave the name empty to have one generated.
  - Create in: with Docker Engine on, choose wslc or Docker.
  - Driver: usually keep the default (`guest`, stored inside the session disk). `vhd` makes a separate disk file with a fixed size.
- **Attach to a container**: in the [run dialog](help:images), type `volume-name:path-in-container` in **Volumes**.
- **See who uses it**: **Used by** lists the containers it's attached to.
- **Remove**: the trash button. The volume and its data are gone **for good**. Containers that use it must be removed first.
- **Prune unused** removes every volume no container uses, listing them first.

Volumes with long names of letters and numbers were created automatically by containers. If you're not sure what one is, check **Used by** before removing it.
