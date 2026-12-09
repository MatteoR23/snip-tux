# Security policy

## Supported versions

Security fixes are prepared for the latest release and for the `main` branch.

## Reporting a vulnerability

Please do not open a public issue for a vulnerability. Use GitHub's private
vulnerability reporting:

<https://github.com/MatteoR23/snip-tux/security/advisories/new>

Include:

- the affected version and installation channel;
- the desktop, session type and distribution;
- a minimal reproduction, if one is possible;
- the impact you believe the issue has.

You will get an acknowledgement as soon as possible. A fix and a release are
prepared before the details are published. Credit is given in the advisory
unless you prefer to stay anonymous.

## Scope

The project is a local screenshot tool. The relevant surface is the capture
path, the portal and X11 backends, the clipboard owner, the tray D-Bus
interface, and the configuration file parser.

Reports about a third-party library should also go to that project; mention it
in the advisory so the dependency can be updated here.
