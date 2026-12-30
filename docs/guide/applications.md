<!-- Made by Nordan -->

# Applications

Choose a package manager, select apps and install, update or remove them. WindowCraft lists 239 apps in 10 categories.

## Choose a package manager

Each row shows the package ID for the selected manager. Open the eye icon to see the app details. The FOSS badge identifies free and open source software.

- WinGet has IDs for 238 entries. WindowCraft uses the Microsoft Store source for ChatGPT Desktop and WhatsApp Desktop. It uses the WinGet catalog for the other 236 entries.
- Chocolatey has IDs for 217 entries. The first Chocolatey install can install Chocolatey itself through WinGet.

The list shows apps available from the selected manager. Switching managers keeps queued apps visible even if the new manager cannot install them. Before installing or uninstalling anything, WindowCraft lists all unavailable selections. Clear those selections or choose a manager that supports every app in the queue.

Select Chocolatey for Internet Download Manager. The CLI and ISO Studio use WinGet. Remove Chocolatey-only apps from a profile before running it from the CLI or bundling it with Windows.

Click a category to filter the list. Hold Ctrl to select several categories. Click the only selected category again to show all of them. Hidden rows keep their selections.

## Install or remove apps

Select the rows you want. Choose Install / Upgrade to run the selected manager for those apps. WinGet installs silently and accepts package and source agreements. Chocolatey runs with `--yes`. Some installers may need a restart.

For Battle.net, WindowCraft lets WinGet use your configured installation folder. If WinGet requires a folder and has none, WindowCraft retries once with `%ProgramFiles(x86)%\Battle.net`.

Chocolatey installs and removes GitHub Desktop with its own package ID. Select Git separately if you also want the command-line tools.

Choose WinGet for Microsoft Teams. The [Chocolatey package for classic Teams](https://community.chocolatey.org/packages/microsoft-teams) targets a [retired client](https://learn.microsoft.com/en-us/microsoftteams/teams-classic-client-end-of-availability). Older profiles still select Teams.

Use WinGet to select the 32-bit or 64-bit Visual C++ runtime. The [Chocolatey runtime package](https://community.chocolatey.org/packages/vcredist140) can install both architectures together. An old profile that only specifies `vcredist2015` leaves the architecture ambiguous, so WindowCraft lists it as skipped.

If WinGet reports `0x8A15008E`, the publisher changed installer types. Check the publisher's migration instructions before removing an existing installation. WindowCraft leaves it in place.

Choose Uninstall to remove the selected apps. Use [Tweaks & Privacy](tweaks.md#appx-packages) for built-in Windows packages.

To reverse a change, uninstall an app you added or reinstall an app you removed. Time Machine cannot recover app data deleted by an uninstaller.

## Check for upgrades

Show Installed reads the programs Windows lists in the registry and matches them to catalog entries in the background. A more specific name such as Firefox ESR takes priority over Firefox. A stale uninstall entry can still appear in the results. You can keep browsing while WinGet checks for upgrades. An arrow points from the installed version to the available version. Each check clears previous upgrade results. If the check fails, the warning explains why.

Upgrade All asks the current manager to update every eligible package it manages. This includes packages outside your selection and the WindowCraft catalog. If WinGet asks for a folder, update that app separately or set `defaultInstallRoot` in WinGet. If WinGet reports error `0x8A15007D`, reopen WindowCraft without administrator rights and retry.

Before using Upgrade All, review the package IDs, especially if you have several editions or architectures installed. WinGet or Chocolatey chooses the installer. To keep a particular channel or architecture, upgrade that package separately. If WinGet reports a network timeout (`0x80072EE2`), check whether the installer already ran before trying again.

## Keep or discard a selection

Completed apps leave the queue. Failed and unprocessed apps stay selected. Check the log, fix the problem and choose Install / Upgrade again to retry them. Clear Selection empties the app queue without uninstalling anything.

If you click the close button or press Alt+F4 with pending selections, the dialog lists the counts for every queue. Press Esc or choose Stay in WindowCraft to keep working. Discard and quit closes the app and clears the selections. During a job, WindowCraft also asks about stopping it. Completed changes stay in place.

![WindowCraft asks whether to discard one pending tweak and three selected apps.](../screenshots/pending.png)

To save the selection for later, open [Tweaks & Privacy](tweaks.md#profiles) and choose Export. To install selected apps at the first sign-in on a new Windows installation, see [ISO Studio](iso.md).
