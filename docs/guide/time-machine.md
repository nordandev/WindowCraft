<!-- Made by Nordan -->

# Time Machine

WindowCraft saves the previous values of tracked settings in `%LocalAppData%\WindowCraft\timemachine.redb`. Keep this file if you want to undo a change later. A WindowCraft snapshot holds settings and a record of the steps that ran. A Windows restore point is a separate option on [Tweaks & Privacy](tweaks.md).

DNS changes, app installs and removals from the AppX tab have no session here. Write down your custom DNS addresses before you change them. Choosing DHCP restores automatic DNS.

## Configuration Drift

The banner lists tweaks whose recorded settings no longer match Windows. Open Time Machine to see the differences. Close the banner to hide it and the sidebar count. The dismissal stays in `settings.json` under `drift_check_state.dismissed` until the set of affected tweaks changes.

### Re-apply

Re-apply repairs registry values and service startup types for the active tweaks in the list. It skips retired tweaks, targets removed from the current catalog and changes you already undid. An older version of WindowCraft may have managed more values for the same tweak.

The repair has its own session. Roll back that session to restore the values found just before the repair. Roll back the original session to restore the values from before the first change. Machine settings and services need administrator rights.

## Snapshot timeline

### Roll Back

Open a session and check its contents. Choose Roll Back and confirm to restore recorded changes in reverse order. A session can contain registry values, service startup types, scheduled task states, Windows components and other operations. WindowCraft disables a component only when the session enabled it. A feature that was already on stays on.

If you applied a tweak again, rolling back the earlier session also undoes later applications of that tweak. Other tweaks in the later sessions stay in place. To keep the earlier settings, roll back only the latest session.

For example, suppose you restored the [classic right-click menu](tweaks.md#restore-the-classic-right-click-menu) in one session, then applied it again and chose Skip the lock screen in a second session. Rolling back the first session restores the original menu. The lock screen stays off until you undo that setting or roll back the second session.

Open or failed sessions can contain work completed before the interruption. WindowCraft records the start and completion of individual operations. It avoids repeating an undo step if the previous attempt may already have run it. An old session with incomplete information may need manual review.

A partial rollback means something remains. Check the completion message and the job log. A snapshot cannot recreate deleted files, recover a removed app's data or re-encrypt a drive. Reinstalling an app can require a network connection and another sign-in.

### Undo one change

Expand the session to compare stored values with the current system. Registry, service and scheduled task rows have individual undo buttons for changes that remain active. Undoing a row also undoes later writes to that value by the same tweak and takes it out of drift checks. Other rows stay tracked.

Use the whole session to undo an operation like enabling a Windows component. The X-Ray Inspector can undo a tweak when WindowCraft has a saved state for it. If you have no snapshot, use Windows settings to choose a new value.

## Reports and logs

### Export Environment Report

This writes `environment-report.json` to the data folder. It includes the WindowCraft version, Windows product, display version, build, architecture, rounded RAM in GB, logical processor count, package manager availability and the status of detectable tweaks. The report omits settings it could not read or that this PC cannot use. A partial match is false.

The report has no fields for user names, machine names, serial numbers, file paths or IP addresses. Review the JSON before sharing it. Delete the file when you no longer need it.

### Last job log

The timeline shows up to 40 recent lines from the latest job. WindowCraft writes job history in `windowcraft.log` in the data folder. It excludes extension runs on user files. When the log grows past 1 MB, WindowCraft renames it to `windowcraft.log.old` and starts a new log.
