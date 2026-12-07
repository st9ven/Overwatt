# Security policy

Overwatt runs with administrator rights and, in eco mode, changes a GPU setting.
Security and safety reports are therefore the highest priority.

## Supported versions

Only the latest release receives fixes. Please update before reporting.

## Reporting a vulnerability

Please **do not open a public issue** for security problems. Instead, use GitHub's
private reporting: on the repository page, go to **Security → Report a vulnerability**.

Include, if you can:

- the Overwatt version and Windows version,
- your GPU model and driver version (`overwatt info --json`),
- steps to reproduce and what you expected to happen.

You can expect an acknowledgement within a few days. Once a fix is released, the
report is credited in the changelog unless you prefer otherwise.

## Scope

In scope: anything that lets Overwatt change state it should not (see [SAFETY.md](SAFETY.md)),
leave a lowered power limit behind, run unintended code with its privileges, read or
write files outside its own folders, or expose data from the user's machine.

If Overwatt ever leaves your GPU in an unexpected state, run `overwatt restore` or use
Windows' *Restart* (not *Shut down*, which keeps the driver state when Fast Startup is on);
power limits set by Overwatt do not survive a restart.
