<!-- Made by Nordan -->

# Time Machine

Time Machine records changes from tweaks, Windows features, update modes, startup entries, and PCIe interrupt settings so you can undo them later. It also spots tweaks that Windows has reset, and stores its data in `%LocalAppData%\WindowCraft`.

## Configuration Drift

When WindowCraft finds tweaks that were reset, it shows a banner on every page, including Time Machine. Click X to hide the banner and sidebar count without changing any Windows settings. The details and Re-apply button remain available under Configuration Drift in Time Machine.

The alert stays hidden across restarts until the set of reset tweaks changes. WindowCraft keeps a fingerprint of that set in `settings.json` under `drift_check_state.dismissed`.

### Re-apply

Writes back the expected registry values and service startup types for every tweak listed under Configuration Drift. Tweaks are listed there when a Windows update or another program has reset them. WindowCraft records the repair in a new session. Your original pre-tweak session stays unchanged, so a later rollback still restores the settings from before the first run.

Changes: Re-applies drifted registry values and service startup types recorded in `snapshots.redb` in the data folder, and logs a new repair session.

Undo: Click Roll Back on the original pre-tweak session in Time Machine, or click Undo This Tweak in X-Ray Inspector.

Note: Administrator rights are required for `HKLM` keys and Windows services.

## Snapshot Timeline

### Roll Back

Reverts every change recorded in a session. The button appears on Committed, Open, and Failed sessions. WindowCraft asks for confirmation, then restores recorded registry values, service startup types, scheduled task states, and Windows optional features that were off beforehand, newest change first. It also runs any undo steps defined for each tweak or feature in the session.

Changes: Reverts the targets recorded for the selected session in `snapshots.redb` and sets the session status to Rolled back, or Partially rolled back when any step has no automatic undo.

Undo: Run the same tweaks or features again from Tweaks & Privacy or System Config & Fixes.

Note: Administrator rights are required for machine-wide registry keys, services, scheduled tasks, and Windows features. Steps with no automatic undo (for example, deleted temporary files or BitLocker decryption) are skipped and named in the completion notice.

### Session expansion and per-change undo

Clicking a session row expands it to show every recorded change in that session. Registry and service rows display the value before, the value after, and the live value (before -> after -> live) so you can compare the recorded change with the current system. Each registry, service, or scheduled task row that has not been rolled back yet has an undo icon button. Use that button when you want to undo one setting without rolling back the whole session.

Changes: Reverts the single selected registry value, service startup type, or scheduled task state from `snapshots.redb` and sets that row to Rolled back.

Undo: Apply the tweak or setting again.

Note: Native action rows, including Windows optional feature steps, cannot be undone per row. To turn off an optional feature that a session enabled, use Roll Back on the whole session.

## Reports and logs

### Export Environment Report

Saves a JSON summary of your system and tweak states to `environment-report.json` in the data folder. It is meant for bug reports and leaves out personal data. The report includes the WindowCraft version, OS product, display version, build, architecture, RAM rounded to GB, logical processor count, whether WinGet and Chocolatey are installed, and true or false states for detectable tweaks. User names, machine names, serial numbers, file paths, and IP addresses are excluded.

Changes: Writes `environment-report.json` in the data folder.

Undo: Delete `environment-report.json` from the data folder.

### Last job log

Shows up to the last 40 lines from the most recent job in the current run, below the timeline. Check this log to see what a job did or why a step failed. WindowCraft appends full job histories to `windowcraft.log` in the data folder, excluding extension runs on user files. When `windowcraft.log` grows past 1 MB, WindowCraft renames it to `windowcraft.log.old` and starts a new log file.

Changes: Read-only view of the latest job output. Full history is written to `windowcraft.log` in the data folder.
