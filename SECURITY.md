# Security policy

## Supported versions

Haven Desktop has no stable release yet. Security fixes ship in the next Microsoft Store update.

## Reporting a vulnerability

Please report a security problem privately by email to contact@cellaxon.com, with "Security" in
the subject. Do not post it publicly (for example in a Store review) before it is fixed.

Include what you found, how to reproduce it, and what it lets an attacker do. You should get a
reply within a week. We will tell you when a fix is released and credit you if you want.

## Scope

The app runs the `wslc` command-line tool with your own Windows account and never needs
administrator rights. Problems that matter most:

- secrets (registry passwords, environment variable values, build arguments) reaching command
  arguments, the diagnostic log or other files;
- a crafted container name, file name, label or Compose file making the app run a different
  `wslc` command than the one shown, or write outside the folder you chose;
- the file window copying something other than what you selected.

Bugs in `wslc` itself or in WSL belong to Microsoft: <https://github.com/microsoft/WSL/issues>.
