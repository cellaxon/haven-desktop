# Haven Desktop privacy policy

**English** | [한국어](privacy.ko.md)

Effective date: not in effect yet. The date will be set when the app is released.

Haven Desktop is a desktop app by CELLAXON Inc. for managing containers on your own Windows PC with
the `wslc` command-line tool that ships with WSL and, if you turn it on, Docker Engine installed in a
WSL distribution. This policy explains what the app does with information.

## Summary

- The app does not collect personal information and sends nothing to CELLAXON. CELLAXON runs no
  server for the app, and the app has no analytics, advertising or crash reporting.
- Everything the app keeps stays on your PC.
- The app connects to the internet only to do what you ask: check an image registry for updates,
  or pull, push and sign in to registries through `wslc` or Docker.

## What the app connects to

| When | Where | What is sent |
|---|---|---|
| You select **Check for updates** on the Images page | The registry of each image (for example Docker Hub, `ghcr.io`) | An anonymous request for the image's current version (an HTTP `HEAD` request for its manifest, and a token request where the registry needs one). Nothing is downloaded. Your Windows proxy and certificate settings apply. |
| You pull, push or build an image, or sign in to a registry | The registry you choose | Sent by `wslc` or Docker Engine, not by the app itself, under that registry's own terms. |

The app makes no other network requests.

## What the app stores on your PC

| What | Where | Contains |
|---|---|---|
| Settings | Your Windows profile (roaming app data) | Theme, language, terminal and list preferences, which WSL distributions' Docker Engine to show, window position |
| Activity history | Local app data, not roamed | The last 500 container, image, volume and network events: names, exit codes, times |
| File transfer log | Local app data, not roamed | The last 500 file transfers: full paths on both sides, sizes, results |
| Diagnostic log | Local app data | The commands the app runs and how they ended. Environment variable values, build arguments and passwords are masked. |

When the app is installed from the Microsoft Store, these files live in the app's own package folder
and Windows removes them when you uninstall the app. You can clear the activity history and the
file transfer log in the app at any time.

## Passwords and secrets

Registry passwords are passed to `wslc` or Docker on standard input only. The app never stores them
and never writes them to its logs. Credentials that `wslc` or Docker keep after you sign in are
managed by those tools.

## Diagnostic reports

If you contact us about a problem, you may choose to send the copy of the diagnostic log made with
**Make a copy to send**. That copy masks your user folder, user name and computer name; container
and image names and paths outside your user folder remain, so please look it over first. We use a
report only to fix the problem and delete it when it is no longer needed.

## Children

The app is a developer tool and is not directed at children.

## Changes

We will update this page when the app's handling of information changes, and change the effective
date above.

## Contact

CELLAXON Inc. — contact@cellaxon.com
