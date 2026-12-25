# Security policy

## Supported versions

Haven Desktop has not been released yet. Until it is, security fixes go into the `main` branch only.
After the first release they will ship as Microsoft Store updates.

## Reporting a vulnerability

Please report a security problem privately by email to contact@cellaxon.com, with "Security" in
the subject. Do not post it publicly (for example in a Store review) before it is fixed.

Include what you found, how to reproduce it, and what it lets an attacker do. You should get a
reply within a week. We will tell you when a fix is released and credit you if you want.

## Scope

The app runs the `wslc` command-line tool with your own Windows account and never needs
administrator rights. Problems that matter most:

- registry passwords reaching command arguments, or any secret (registry passwords, environment
  variable values, build arguments) reaching the diagnostic log or another file the app writes;
- a crafted container name, file name, label or Compose file making the app run a different
  `wslc` command than the one shown, or write outside the folder you chose;
- the file window copying something other than what you selected.

Bugs in `wslc` itself or in WSL belong to Microsoft: <https://github.com/microsoft/WSL/issues>.

## Known limitation: values in command arguments

When you run a container, bring up a Compose file with `wslc` or build an image, the app passes
environment variable values and build arguments to `wslc` or `docker` as command arguments. The
diagnostic log masks them, but while the command runs they can be seen by:

- other programs running under your Windows account, and administrators;
- security or audit software that records process command lines, which may keep them;
- with Docker Engine, other users and processes in the same WSL distribution.

For values that must not be exposed this way, put them in a file and use the **Env file** option (or
`env_file` in a Compose file); then only the file's path is passed. Values set on a container can
also be read later with `inspect`, whichever way they were passed. Don't put secrets in build
arguments.
