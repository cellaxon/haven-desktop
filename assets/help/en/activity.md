# Activity

**Use it to**: look back at what happened and when, such as "why did that container stop earlier?".

![Activity screen](shots/activity.png)

Lists container starts, stops and exits, health changes, image downloads and removals, and volume and network changes, newest first. The last 500 entries are kept across restarts, and changes made outside the app (in a command window, for example) are recorded too.

- Filter with **All / Containers / Images / Volumes and networks / Problems**, or type a name in the search box.
- **Problems** collects containers that turned unhealthy, containers that ended unexpectedly (a non-zero exit code) and failed actions. The red number next to **Activity** in the menu counts problems you haven't seen yet.
- An orange **No events recorded** row marks time when the app was closed or its connection dropped; anything that happened then isn't in the log.
- The same event repeated within a short time is merged into one row with a count (×2).
- The trash button at the top right clears the log.
