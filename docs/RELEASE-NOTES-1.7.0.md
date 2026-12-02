<!-- Made by Nordan -->
# WindowCraft 1.7.0

WindowCraft checks GitHub for its own new versions and can install them, and the project moved to the GitHub account nordandev.

## New versions

Settings, About, has a new row, New versions, with three choices:

- Off: no automatic check. Check now still asks GitHub when you click it.
- Notify, the default: WindowCraft asks GitHub for its newest release at each start and shows a banner when there is a newer one. The installed copy also asks once a day from the scheduled task and shows a Windows notification, once per new version. A click on it opens WindowCraft.
- Install: as Notify, and when the installed copy finds a newer release at startup and no job is running, it downloads `WindowCraft-<version>-<arch>-setup.exe`, checks it against `SHA256SUMS.txt` of the same release, runs it with `/passive /norestart`, closes and starts again after the setup. It tries each version once, so a setup that fails or is declined in the UAC prompt is not retried at every start; the banner stays.

The banner offers Install now in the copy installed in `%ProgramFiles%\WindowCraft` and Download (the release page) in a portable copy. Pre-releases are never offered. The request goes to `api.github.com` and carries the app version in the user agent and nothing about the computer. The setup is downloaded into `%LocalAppData%\WindowCraft\updates`, locked to Administrators and SYSTEM when WindowCraft runs elevated, and the next start deletes it.

The installed copy keeps its scheduled task (`\WindowCraft drift check (<user>)`) in line with these settings at each start. A portable copy creates no task for the update check. Uninstall removes the task and the data folder as before.

## Other changes

- The project is at github.com/nordandev/WindowCraft and github.com/nordandev/WindowCraftExtensions. GitHub forwards the old windowcraftdev links. The extension list keeps its download links on the old address while 1.6.0 is in use, because 1.6.0 accepts no other; 1.7.0 accepts both.
- Page tips no longer show the "Tip" line with the page icon above the title.
- Secondary and tertiary text is a little darker in both themes, and Cascadia Mono text uses the Medium weight.
- The privacy page, the terms and the README describe the update check.

## Tested

`cargo test --release --workspace` passes, and `cargo clippy --release --workspace` has no warnings. New tests cover the version comparison, drafts and pre-releases, broken answers, reading `SHA256SUMS.txt`, the three modes in `settings.json`, the once-a-day schedule, the once-per-version automatic install, the banner and the old extension links. A live test read the real latest release and found the setup and its SHA-256 in `SHA256SUMS.txt`. The Settings page was checked in rendered screenshots and in the running app.

Not tested: an actual update from 1.6.0 or 1.7.0 to a newer release, the Windows notification of the scheduled task, and the Install mode with and without elevation. These need a later release and run in the VM.
