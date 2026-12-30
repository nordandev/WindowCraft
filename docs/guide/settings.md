<!-- Made by Nordan -->

# Settings

Settings controls WindowCraft's language, theme, scheduled drift checks, page tips, app updates, and support links. Your preferences are saved in `settings.json` inside `%LocalAppData%\WindowCraft`.

If Windows denies read access, WindowCraft reports the error and keeps the file. If the contents are invalid, it saves the original bytes in `settings.json.bad` before writing new preferences. A failed save stops the scheduled task change. Check Settings after fixing file access.

## General

### Language

Selects the interface and catalog language: English, Polski, Deutsch, Français, Español, Italiano, Português (Brasil), or Українська. Pick your preferred language here at any time. The interface updates immediately. On startup, if `settings.json` has no `language` value, WindowCraft checks `HKLM\SOFTWARE\WindowCraft\Language` and then falls back to `GetUserDefaultUILanguage`.

Changes: Updates the `language` key in `settings.json` in the data folder.

Undo: Pick another language in the list.

### Theme

Switches the window appearance between Windows, Dark, and Light. Pick Windows to follow your system light, dark, and high-contrast settings, or pick Dark or Light to keep one theme. The backdrop updates right away. The sun and moon switch at the bottom of the sidebar picks Light or Dark; Windows is only in Settings.

Changes: Updates the `appearance` key in `settings.json`.

Undo: Select another theme chip, or use the sun and moon switch in the sidebar.

Note: Window translucency (Mica) requires Windows transparency settings to be on, Windows high contrast to be off, and the tiny-skia software renderer.

## Reverted tweaks

### Check automatically

Sets how often a background drift check compares applied tweaks with the live system: Never (0 days), Daily (1 day), Every 7 days (7 days), or Every 30 days (30 days). WindowCraft shows a notification when the check finds a tweak that Windows has reset. When enabled, WindowCraft registers Task Scheduler task `\WindowCraft drift check (<username>)` to run `windowcraft.exe --scheduled-check` 3 minutes after sign-in and daily at 12:00 without elevation.

Changes: Updates `drift_check.interval_days` in `settings.json`, and registers or deletes Task Scheduler task `\WindowCraft drift check (<username>)`.

Undo: Select Never. The scheduled task is deleted once Check after Windows updates is off and, in an installed copy, New versions is set to Off.

### Check after Windows updates

Triggers a drift check on the next scheduled run whenever your Windows build and UBR string changes from the last recorded check.

Changes: Updates `drift_check.after_updates` in `settings.json`, and registers or deletes `\WindowCraft drift check (<username>)`.

Undo: Turn off the switch. The scheduled task is deleted once Check automatically is Never and, in an installed copy, New versions is set to Off.

### Check now

Compares all applied tweaks in the snapshot store against the live system right away. Click Check now after a Windows update or system change to check immediately. If any tweak changed, WindowCraft updates the Configuration Drift banner and records the current timestamp and OS build. Clicking the X button on the Configuration Drift banner hides it until the set of reset tweaks changes; WindowCraft keeps a fingerprint of that set in `drift_check_state.dismissed`.

Changes: Updates `drift_check_state.last_run`, `drift_check_state.build`, and (when the banner is closed) `drift_check_state.dismissed` in `settings.json`.

## Tips

### Show the tips again

Click Reset to see a tip the next time you open each page. This clears `tips.seen` and sets `tips.off` to `false` in `settings.json`.

A normal launch opens Applications with no items selected. Next marks the tip as seen and opens the next page with an unread tip. Done marks the last tip as seen. Don't show again turns off all tips.

Press Escape, click outside a tip or switch pages to close it without marking it as seen. Opening a page, item, preset or profile from the command line hides tips for that session. You can turn them back on with Reset.

## About

### New versions

Controls what WindowCraft does when a new release comes out: Off, Notify (the default), or Install. Keep Notify to be told about updates, choose Install so an installed copy updates itself, or choose Off to stop automatic checks. In Notify or Install mode, WindowCraft queries `https://api.github.com/repos/nordandev/WindowCraft/releases/latest` at each start. The scheduled task checks at most once a day and shows one Windows notification per new version. Drafts and pre-releases are never shown. When a newer release is available, a banner shows Install now in a copy installed in `%ProgramFiles%\WindowCraft`, or Download (opening the release page) in a portable copy, and closes with its X button. In Install mode, an installed copy starts the update automatically at startup when no job is running. It tries each version once.

To install an update, WindowCraft fetches `SHA256SUMS.txt` from GitHub, downloads `WindowCraft-<version>-<arch>-setup.exe` into `updates` in the data folder, and checks its SHA-256 hash. When WindowCraft runs elevated, it locks `updates` to `Administrators` and `SYSTEM` first. It then runs the setup with `/passive /norestart`, closes WindowCraft, and starts WindowCraft again after setup finishes. The next start deletes the `updates` folder.

Changes: Updates `app_update.mode`, `app_update.last_run`, `app_update.notified`, and `app_update.attempted` in `settings.json`. In an installed copy, registers `\WindowCraft drift check (<username>)` while the mode is not Off, and deletes it when the mode is Off and both drift options are off.

Undo: Select Off. An installed update stays; to go back, install an older setup from GitHub Releases.

### Check now (new versions)

Queries GitHub for the newest WindowCraft release right away in every mode. Click Check now when you want to check manually. The row shows whether you have the newest version, a newer release with Install now or Download, or the error.

Changes: None.

### Support

Launches your default mail client addressed to `mailto:support@windowcraft.dev`.

Changes: None.

### Website

Opens `https://windowcraft.dev` in your default web browser.

Changes: None.
