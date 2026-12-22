<!-- Made by Nordan -->
# WindowCraft 2.2.3

WindowCraft asks before it discards pending selections. If you have tweaks waiting to run or apps you have yet to install, press Esc or choose Stay in WindowCraft. Discard and quit closes the app without running the remaining items.

## Selections and status

- The warning counts queued tweaks, apps, AppX packages and optional features, even after you switch pages. Apps that fail to install stay selected for another attempt. The same check applies when you restart as administrator or start an update.
- A status like `Partial 4/14` means 4 of the 14 settings for that tweak already match. Hover over the count for an explanation or open the eye icon to inspect the values.
- Tab and Shift+Tab move between the answers in a confirmation dialog. The focus ring moves with the selection. Pressing the close button again puts the focus back on the choice that keeps the window open.

## Tweaks and Time Machine

WindowCraft records each step of a tweak so Time Machine can undo completed steps after an interruption. If you request a restore point and Windows cannot create one, the queue stops before applying the changes. Repairing a reverted setting preserves the original value for rollback.

- Limit Windows telemetry leaves Defender sample submission and Windows Error Reporting alone.
- Recall snapshots, resetting saved folder views and resetting the Windows component base have separate controls. Resetting the component base prevents removal of updates already installed. Check the warning before you run it.
- Older profiles can contain six retired options for Store search, unsigned Remote Desktop files, Adobe network access, disabling IPv6 and two sleep settings. Import lists the IDs it skips. Earlier history remains available.
- Scripts that apply a preset or profile must supply `--confirm-item ID` for each operation that needs separate approval. WindowCraft checks the list before starting.

## Apps, updates and DNS

WinGet uses the Microsoft Store source for Store IDs. A failed upgrade check now shows an error. AppX removal reports installed packages and provisioning separately. The removable list excludes Windows Advanced Settings.

Windows Update modes leave the device metadata policy alone. DNS changes cover IPv4 and IPv6. If a later adapter fails, WindowCraft tries to restore the ones it already changed. Time Machine does not save DNS changes. Write down any custom addresses first. Failed DNS queries count as timeouts in the ranking.

## ISO Studio

ISO Studio checks the chosen edition and update files again before building. It checks free space at the destination and keeps the previous ISO until the replacement is ready. A resumed build uses the output path you confirm. USB preparation finishes file conversion and splitting before it erases the drive.

The download result tells you whether WindowCraft checked a SHA-256 hash. Recipe and component exports use `.json` and `.txt`. Both protect the selected ISO and working files. The builder checks an existing `report.json` before writing its own.

Lite and Core keep the Windows hardware checks and automatic device encryption. You can change those settings separately in Custom. The dark theme now applies to the first account. Setup waits for bundled apps to finish before it removes their installation files.

## Installation and removal

Upgrades keep your WindowCraft history. If the uninstaller cannot remove saved data, it reports the error so you can close the program that holds the file and retry. Uninstalling WindowCraft removes its history. Roll back any settings you want to restore before you uninstall it.
