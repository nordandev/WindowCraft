<!-- Made by Nordan -->

# Applications

Choose a package manager, select apps and install, update or remove them. WindowCraft lists 239 apps in 10 categories.

## Choose a package manager

Each row shows the package ID for the selected manager. Open the eye icon to see the app details. The FOSS badge identifies free and open source software.

- WinGet has an ID for every entry. WindowCraft uses the Microsoft Store source for ChatGPT Desktop and WhatsApp Desktop. It uses the WinGet catalog for the other entries.
- Chocolatey has IDs for 220 entries. If a row says "not available from this source", switch to WinGet. The first Chocolatey install can install Chocolatey itself through WinGet.

Click a category to filter the list. Hold Ctrl to select several categories. Click the only selected category again to show all of them. Hidden rows keep their selections. Switching managers also keeps your selections, so check the IDs before you run the queue.

## Install or remove apps

Select the rows you want. Choose Install / Upgrade to run the selected manager for those apps. WinGet installs silently and accepts package and source agreements. Chocolatey runs with `--yes`. Some installers may need a restart.

Choose Uninstall to remove the selected apps. Use [Tweaks & Privacy](tweaks.md#appx-packages) for built-in Windows packages.

To reverse a change, uninstall an app you added or reinstall an app you removed. Time Machine cannot recover app data deleted by an uninstaller.

## Check for upgrades

Show Installed reads the programs Windows lists in the registry and matches them to catalog entries in the background. You can keep browsing the list while WindowCraft checks the versions. WinGet checks for upgrades separately. An arrow between two versions shows the installed version on the left and the available version on the right. If WinGet fails, read the warning before you rely on the list.

Upgrade All asks the current manager to update every eligible package it manages. This includes packages outside your selection and the WindowCraft catalog.

## Keep or discard a selection

Completed apps leave the queue. Failed and unprocessed apps stay selected. Check the log, fix the problem and choose Install / Upgrade again to retry them. Clear Selection empties the app queue without uninstalling anything.

If you click the close button or press Alt+F4 with pending selections, the dialog lists the counts for every queue. Press Esc or choose Stay in WindowCraft to keep working. Discard and quit closes the app and clears the selections. During a job, WindowCraft also asks about stopping it. Completed changes stay in place.

![WindowCraft asks whether to discard one pending tweak and three selected apps.](../screenshots/pending.png)

To save the selection for later, open [Tweaks & Privacy](tweaks.md#profiles) and choose Export. To install selected apps at the first sign-in on a new Windows installation, see [ISO Studio](iso.md).
