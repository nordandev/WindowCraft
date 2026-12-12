<!-- Made by Nordan -->

# Settings

Settings controls WindowCraft's language, theme, scheduled drift checks, first-start guidance, app updates, and support links. Your preferences are saved in `settings.json` inside `%LocalAppData%\WindowCraft`.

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

## Introduction and tips

### Show the introduction again

Clicking Show sets onboarding back to pending and opens the 5-step first-start question wizard. Any answers you picked earlier stay filled in.

Changes: Sets `onboarding.status` to `"pending"` in `settings.json`.

Undo: Click Skip on any wizard screen or press Escape.

### Show the tips again

Resets the list of seen page tips and turns tips back on when you click Reset, so each page shows its tip card on your next visit. If the first-start questions were still pending, Reset sets them to skipped so tips can display.

Changes: Clears `onboarding.tips_seen` and sets `onboarding.tips_off` to `false` in `settings.json`.

Undo: Click Don't show again on any page tip card.

### Intro at start

Plays the short logo animation, about 4.6 seconds, each time WindowCraft opens. A click or a key skips it. It does not play when Windows has animations turned off, or when WindowCraft starts with `--open`, `--inspect`, `--config` or `--preset`. The switch is on by default.

Changes: Updates the `intro` key in `settings.json`.

Undo: Turn the switch back on.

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

## First-start questions and page tips

The first-start wizard opens automatically on a first guided launch. Passing `--open`, `--inspect`, `--config`, or `--preset` bypasses it. Clicking an answer or pressing number keys 1 to 4 advances through four questions to a Your plan summary with Back, Skip, and Start buttons. Pressing Enter triggers Start, and pressing Escape triggers Skip. Clicking Start ticks items on their pages without applying any system change.

### What do you want to do with WindowCraft?

Step 1 records your goal and tailors the starter plan to match.

- Fresh install, slimmed down: queues the 14 default AppX package removals in addition to tweaks.
- Privacy: queues tweaks without extra AppX or Inspector additions.
- Games and performance: points your plan to MSI mode and interrupt priority in System & Gaming Inspector.
- General tidy-up: opens the Cleaner tab instead of Tweaks & Privacy after you click Start.

Changes: Updates `onboarding.answers.goal` in `settings.json`.

Undo: Reopen the wizard with Show on Show the introduction again, or click Skip.

### Do you want to keep your files?

Step 2 controls which Cleaner targets WindowCraft ticks automatically after your next scan. Choose Yes, keep them to tick only System targets (temporary files, CBS and DISM logs, and minidumps) that have files. Choose No, the system is new to tick GPU shader caches and developer caches that have files too. ISO Studio work files stay unticked either way.

Changes: Updates `onboarding.answers.keep_files` in `settings.json`.

Undo: Change your selection in the Cleaner tab after scanning, or rerun the introduction.

### Will you build your own Windows ISO?

Step 3 sets whether [ISO Studio](iso.md) appears in your summary plan. Choose Yes to add [ISO Studio](iso.md) to the plan, or No to leave it off.

Changes: Updates `onboarding.answers.build_iso` in `settings.json`.

Undo: Reopen the wizard with Show on Show the introduction again, or open ISO Studio from the sidebar.

### How much should change?

Step 4 chooses how many tweaks the wizard queues when you click Start.

- Carefully: queues the Minimal preset (6 tweaks).
- Standard: queues the Standard preset (13 tweaks).
- Everything: queues the Advanced preset (21 tweaks) plus the 14 default AppX package removals.

Changes: Updates `onboarding.answers.depth` in `settings.json`.

Undo: Click Clear on [Tweaks & Privacy](tweaks.md) for the queued tweaks. AppX removals queued by Everything or Fresh install, slimmed down stay ticked on the AppX Packages tab until you untick them.

### Tip

Appears in the lower-right corner on your first visit to each sidebar page after the wizard finishes or is skipped. Click Next to save that page's tip as seen and open the next unseen page (or Done on the last unseen page). Clicking Don't show again disables all tips. Pressing Escape, clicking outside the card, or switching pages closes the card without saving it as seen.

Changes: Updates `onboarding.tips_seen` or `onboarding.tips_off` in `settings.json`.

Undo: Click Reset on Show the tips again in Settings.
