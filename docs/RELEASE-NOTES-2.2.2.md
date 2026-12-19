<!-- Made by Nordan -->
# WindowCraft 2.2.2

WindowCraft opens without the logo animation, and Disk Cleanup can finish without waiting for a click.

## Startup and navigation

The first launch goes straight to the setup questions. You can still skip them or open them again in Settings. The logo animation and its switch are gone.

WindowCraft reuses icons when it builds a page. Applications sorts only the distinct category names. When you use English, the interface and the engine share a single catalog. Opening Time Machine directly no longer starts two checks for changes to your tweaks.

Labels and package names now use Consolas where they used Cascadia Mono. This fixes unreadable text on Windows installations without Cascadia Mono. With software rendering, WindowCraft skips drop shadows that could darken a dialog as you moved the pointer over it.

## Tweaks and rollback

- Disk Cleanup now handles the final disk space report that could leave an unattended run waiting for an hour. Component cleanup can then run.
- Turning off the New Outlook tweak no longer leaves it marked as partly applied.
- Undo removes empty Razer and Logitech folders that WindowCraft created. It keeps existing folders and any files added since the change.
- Rolling back OneDrive removal restores the original startup entry.
- Restoring Widgets reinstalls Windows Web Experience for the current user. Time Machine reports a partial rollback because the runtime and registration for new accounts are still missing.
- If Windows keeps Edge or a protected AI package installed, WindowCraft reports it. The other AI settings can still take effect. On Windows 11 Pro 26H2 build 26300.10251, Windows kept CoreAI installed after a restart.

## Windows Update and the command line

The enabled update modes keep delayed automatic start for Update Orchestrator. They also preserve delayed automatic start for BITS when Windows uses it.

`windowcraft-cli.exe --close-running` now returns the result of the close operation. A run that applies only part of a tweak reports the failure without printing "Applied 0 items".
