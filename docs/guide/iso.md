<!-- Made by Nordan -->

# ISO Studio

ISO Studio opens a Windows 11 ISO, edits the chosen edition offline, and writes a new bootable ISO or a USB drive. Every removal and registry change happens inside the mounted image through the DISM API, offline registry hives, and protected file removal before the output media is created.

Work files and downloaded ISOs live in `%LocalAppData%\WindowCraft\iso`.

## Resume and recovery banner

When an earlier build left `build.json` in `%LocalAppData%\WindowCraft\iso`, a banner appears at the top of the page.

### Resume

Continues an interrupted build from the stage after its last saved checkpoint in `build.json`. The button appears when a build stopped cleanly between stages and no image is mounted. Resume can use a new output path or a changed Keep work files setting, and keeps the original mode, groups, and options.

Changes: Continues writing work files in `%LocalAppData%\WindowCraft\iso`, the output ISO, and `report.json`.

Undo: Delete the created `.iso` file and clean ISO Studio work files in the Cleaner tab of [System & Gaming Inspector](inspector.md).

### Clean up

Unloads stale `WC<pid>_*` offline registry hives, discards any mounted image under `mount` or `boot_mount` with `dism.exe /Unmount-Image /Discard`, and clears orphaned DISM mount points. WindowCraft asks for confirmation first. If the build stopped while `install.wim` was mounted, Clean up discards the uncommitted image changes and resets the checkpoint to the exported working image so Resume can continue from the mount step.

Changes: Unmounts discarded images, unloads stale hives, and updates `build.json` in `%LocalAppData%\WindowCraft\iso`.

Undo: The source ISO is untouched. Start a new build or click Resume.

### Publish without the limit

Moves an ISO that exceeded ISO size limit (MB) out of `%LocalAppData%\WindowCraft\iso\oversized.iso` to the chosen output path without running the build again, then writes `report.json`.

Changes: Moves `oversized.iso` to the output path and writes `report.json`.

Undo: Delete the created `.iso` file.

## 1. Source

### Download from Microsoft

Fetches the latest official Windows 11 ISO from `microsoft.com` in the architecture and language you pick. Choose `x64` or `ARM64`, click Find languages, pick a language from the list and click Download. The list starts on the language of your Windows, or on English when Microsoft has no ISO in that language. WindowCraft saves the ISO to `%LocalAppData%\WindowCraft\iso\Win11.iso`, puts that path in the source ISO box, and checks the SHA-256 hash when Microsoft publishes one on the download page.

Changes: Writes `%LocalAppData%\WindowCraft\iso\Win11.iso`.

Undo: Delete `Win11.iso` manually or clean ISO Studio work files in the Cleaner tab of [System & Gaming Inspector](inspector.md).

Note: Microsoft blocks its download API on some networks with error code `715-123130`. When that happens, download the ISO in a browser and paste the direct link into the link box below.

### Browse

Opens a file picker filtered to `*.iso` and puts the chosen path into the source ISO box. Use Browse when you already have a Windows 11 ISO on disk.

Undo: Clear or replace the path in the text box.

### Open

Mounts the source ISO read-only, validates that `sources\install.wim` or `sources\install.esd` holds a Windows 11 image, reads the list of editions, and unmounts the ISO without copying its files. Click Open after choosing or downloading a source ISO.

Changes: None (read-only).

Note: Rejects media that has no Windows 11 image.

### Direct download URL from microsoft.com/software-download/windows11

Accepts a direct Windows 11 ISO link. The Expected SHA-256 (optional) box next to it takes the hash of the file. Click Download to fetch the file into `%LocalAppData%\WindowCraft\iso\Win11.iso` and place its path in the source ISO box. When you enter a SHA-256 hash, WindowCraft checks the file before keeping it.

Changes: Writes `%LocalAppData%\WindowCraft\iso\Win11.iso`.

Undo: Delete `Win11.iso` manually or clean ISO Studio work files in the Cleaner tab of [System & Gaming Inspector](inspector.md).

## 2. Edition

This section appears after Open reads the source ISO. It lists every edition inside `sources\install.wim` or `sources\install.esd` with its index, architecture, and build number. Pick the edition you want the new media to install.

Changes: Exports only the chosen edition into the new install image, pins `/IMAGE/INDEX` to `1` in `autounattend.xml`, writes `sources\ei.cfg` with the `Retail` channel and `VL = 0`, and deletes `sources\PID.txt`.

Undo: Select another edition before building or writing.

Note: Defaults to Windows 11 Pro (`Professional`) when present, or the first listed edition otherwise. Windows Server editions are rejected during preflight.

## 3. Build mode

Pick one of three build modes. Changing any group checkbox while Lite or Core is selected switches the mode to Custom with that group list.

### Lite

Selects 41 groups across Apps, System parts, Privacy, and Setup. Lite removes built-in apps, Microsoft Edge, and OneDrive setup, turns off telemetry and ads, and writes the hardware-check bypass. Windows Update, Microsoft Defender, and WinRE keep working. Component cleanup runs without `/ResetBase`.

Undo: Select another build mode before building.

### Core

Selects 47 groups: all 41 Lite groups plus the 6 irreversible Servicing (Core) groups. Core resets the component store with `/ResetBase`, truncates `winre.wim` to 0 bytes, turns off Windows Update and Microsoft Defender, trims `Windows\WinSxS` to a boot whitelist, and removes optional packages. The page shows a warning under Core, and building asks for confirmation. Use Core only in throwaway virtual machines.

Undo: Select another build mode before building.

Note: A Core image cannot receive Windows updates or be repaired, and it has no antivirus.

### Custom

Lets you tick any of the 57 groups yourself, including the 6 System files (Custom only) groups that are not part of Lite or Core. Use the Start from buttons (`Nothing`, `Lite`, `Core`) above the list to reset your checkboxes to a starting point.

Undo: Select another build mode or another Start from preset before building.

## 4. What the image loses

Lists all 57 removal groups in 6 categories and shows how many groups are selected.

Groups that stop future Windows updates or repair carry the `no updates` tag. When any tagged group is selected, WindowCraft asks for confirmation before starting the build.

Four groups have a `Disable only` chip when ticked: Recall, Turn off Windows Update, Turn off Microsoft Defender, and Printing. With `Disable only` on, WindowCraft disables the group's services, features, and registry policies instead of deleting packages, files, or payloads.

Hardware-check bypass writes its `LabConfig` values into the offline `SYSTEM` hive of `boot.wim` index 2 and of the Windows image. When any selected group trims `Windows\WinSxS` or removes System files (Custom only) payloads, WindowCraft also writes `Windows\System32\Winpeshl.ini` and `wc-setup.cmd` into `boot.wim` index 2 so Windows Setup launches the classic `sources\setup.exe`.

The 6 categories and their 57 groups are listed below.

### Apps (32 groups)

All 32 groups are optional in Custom mode. Lite and Core include 29 of them and leave out Windows Terminal, Paint, and Camera.

| Group | Modes | What it does |
| --- | --- | --- |
| Copilot | Lite, Core | Removes the Copilot app and turns Copilot and the Edge sidebar off by policy. |
| New Outlook | Lite, Core | Removes the new Outlook app and stops Windows Update from installing it again. Requires Block app reinstalls. |
| Microsoft Teams | Lite, Core | Removes Teams, blocks its silent install, and hides the Chat icon. |
| Dev Home | Lite, Core | Removes Dev Home and stops Windows Update from installing it again. Requires Block app reinstalls. |
| Cortana | Lite, Core | Removes the Cortana app. |
| Clipchamp | Lite, Core | Removes the Clipchamp video editor. |
| Bing News, Weather and Search | Lite, Core | Removes the News, Weather, and Bing Search apps. |
| Solitaire Collection | Lite, Core | Removes Microsoft Solitaire Collection. |
| Microsoft 365 app | Lite, Core | Removes the Microsoft 365 app. |
| OneNote | Lite, Core | Removes the OneNote app that comes with Windows. |
| Power Automate | Lite, Core | Removes Power Automate Desktop. |
| Microsoft To Do | Lite, Core | Removes the To Do app. |
| People | Lite, Core | Removes the People app. |
| Clock | Lite, Core | Removes the Clock app with its alarms and timers. |
| Mail and Calendar | Lite, Core | Removes the old Mail and Calendar apps. |
| Feedback Hub | Lite, Core | Removes Feedback Hub. |
| Maps | Lite, Core | Removes the Maps app. |
| Sound Recorder | Lite, Core | Removes Sound Recorder. |
| Phone Link | Lite, Core | Removes Phone Link and the service that connects phones. |
| Media Player and Movies & TV | Lite, Core | Removes Media Player and Movies & TV. |
| Quick Assist | Lite, Core | Removes Quick Assist, the remote help app. |
| Microsoft Family | Lite, Core | Removes the Family Safety app. |
| Skype | Lite, Core | Removes Skype. |
| Sticky Notes | Lite, Core | Removes Sticky Notes. |
| 3D Viewer and Mixed Reality | Lite, Core | Removes 3D Viewer and the Mixed Reality Portal. |
| Wallet | Lite, Core | Removes the Wallet app. |
| Get Help and Tips | Lite, Core | Removes Get Help, Tips, and the Start welcome app. |
| OEM extras | Lite, Core | Removes the Intel and Dolby apps that some images carry. |
| Xbox apps | Lite, Core | Removes the Xbox app and Game Bar while keeping Xbox sign-in. |
| Windows Terminal | Custom | Removes Windows Terminal. Command Prompt and PowerShell still work. |
| Paint | Custom | Removes Paint. It can be reinstalled from the Store. |
| Camera | Custom | Removes the Camera app. |

### System parts (4 groups)

Lite and Core include 3 of the 4 groups and leave out Edge WebView2.

| Group | Modes | Flags | What it does |
| --- | --- | --- | --- |
| Microsoft Edge | Lite, Core |  | Deletes the Edge browser and Edge Update. |
| Edge WebView2 | Custom |  | Deletes WebView2. Widgets and apps built on it stop working. |
| OneDrive setup | Lite, Core |  | Deletes the OneDrive installer and turns OneDrive file sync off by policy. |
| Recall | Lite, Core | Disable only | Turns the Recall feature off and blocks it by policy. |

### Privacy (5 groups)

| Group | Modes | What it does |
| --- | --- | --- |
| Telemetry | Lite, Core | Sets diagnostic data to the minimum and turns off the advertising ID and typing data. |
| Telemetry tasks | Lite, Core | Deletes scheduled tasks that collect compatibility and usage data. |
| Ads and suggestions | Lite, Core | Stops suggested apps, tips, and silent app installs in Start and Settings. |
| Empty Start menu | Lite, Core | Starts the Start menu with no pinned apps. |
| Block app reinstalls | Lite, Core | Stops Windows Update from installing New Outlook or Dev Home after setup. |

### Setup (4 groups)

| Group | Modes | What it does |
| --- | --- | --- |
| Skip hardware checks | Lite, Core | Skips TPM 2.0, Secure Boot, CPU, RAM, and disk checks in `boot.wim` index 2 and in the image. The CPU still needs SSE4.2 and POPCNT. |
| No reserved storage | Lite, Core | Turns off reserved storage so Windows does not set aside about 7 GB for updates. |
| No automatic encryption | Lite, Core | Stops Windows from turning on BitLocker device encryption automatically. |
| Local account | Lite, Core | Lets you create a local account in OOBE without internet access. |

### Servicing (Core) (6 groups)

All 6 groups carry the `no updates` tag.

| Group | Modes | Flags | What it does |
| --- | --- | --- | --- |
| Reset component store | Core | no updates | Runs `StartComponentCleanup /ResetBase`. Installed updates can no longer be uninstalled. |
| Remove recovery environment | Core | no updates | Truncates `winre.wim` to 0 bytes. Reset this PC and Startup Repair stop working. |
| Turn off Windows Update | Core | no updates, Disable only | Stops update services and points Windows Update at localhost. |
| Turn off Microsoft Defender | Core | no updates, Disable only | Stops Defender services and removes its package. The system has no antivirus. |
| Trim WinSxS | Core | no updates | Keeps only the `Windows\WinSxS` folders Windows needs to start and launches classic setup via `Winpeshl.ini`. Skipped if deferred CBS packages remain. |
| Optional packages | Core | no updates | Removes Internet Explorer mode, Windows Media Player, WordPad, Steps Recorder, and handwriting, speech, and OCR packages. |

### System files (Custom only) (6 groups)

All 6 groups are available only in Custom mode, carry the `no updates` tag, and launch classic setup via `Winpeshl.ini`.

| Group | Flags | What it does |
| --- | --- | --- |
| 32-bit app support | no updates | Deletes `SysWOW64`. 32-bit programs and many installers stop working. |
| .NET Framework | no updates | Deletes the `.NET Framework` folder. Windows PowerShell 5.1 and `.NET Framework` programs stop working. |
| Input method editors | no updates | Deletes IME files. Chinese, Japanese, and Korean input stops working. |
| Speech and OCR | no updates | Deletes speech, voice, and text recognition files. Narrator voices stop working. |
| Printing | no updates, Disable only | Deletes printer drivers and stops the print spooler. Printing, including to PDF, stops working. |
| Wallpapers, sounds and Help | no updates | Deletes wallpapers, lock screen pictures, system sounds, and Help files. |

## 5. Options

### Final compression

Sets the format and compression of the final install image inside the output ISO or USB media.

- Recovery ESD (smallest): exports `sources\install.esd` with recovery compression. Smallest output, slowest build.
- Maximum WIM: exports `sources\install.wim` with maximum compression. Larger output, can be serviced again later.
- Fast WIM: exports `sources\install.wim` with fast compression. Largest output, fastest export.

Undo: Pick another option before building.

### Turbo

Uses up to 8 copy threads when extracting the source ISO instead of up to 4. In Core mode (or when Final compression is Fast WIM), it also exports the temporary working image with fast compression. Final compression stays as chosen.

Undo: Turn off the switch before building.

### Compact installation

Writes `<Compact>true</Compact>` into `autounattend.xml` so Windows Setup compresses system files with Compact OS during installation. On by default.

Undo: Turn off the switch before building.

### Remove leftover data

Deletes update caches, temporary files, CBS and DISM logs, minidumps, live kernel reports, and Windows Error Reporting queues inside the mounted image (`Windows\SoftwareDistribution\Download\*`, `Windows\Temp\*`, `Windows\Logs\CBS\*`, `Windows\Logs\DISM\*`, `Windows\Minidump\*`, `Windows\LiveKernelReports\*`, `ProgramData\Microsoft\Windows\WER\ReportQueue\*`, `ProgramData\Microsoft\Windows\WER\ReportArchive\*`).

Undo: Turn off the switch before building.

### Turn on .NET 3.5

Enables `.NET Framework 3.5` offline from `sources\sxs` during the build.

Undo: Turn off the switch before building.

### Leave out the .NET 3.5 files

Deletes `sources\sxs` from the staged media before creating the ISO, which saves a few hundred MB. Turning `.NET Framework 3.5` on later requires other media or Windows Update.

Undo: Turn off the switch before building.

### Shrink boot.wim

Exports only index 2 (Windows Setup) of `sources\boot.wim` with maximum compression and replaces `boot.wim` with that smaller single-image file.

Undo: Turn off the switch before building.

### Local account setup

Sets `BypassNRO = 1` in the `specialize` pass and `<HideOnlineAccountScreens>true</HideOnlineAccountScreens>` in the `oobeSystem` pass of `autounattend.xml` so OOBE lets you create a local account without a Microsoft account. On by default.

Undo: Turn off the switch before building.

### Dark mode by default

Sets dark theme colors in `autounattend.xml` (`SystemUsesLightTheme` and `UWPAppsUseLightTheme` set to `false`) and writes `AppsUseLightTheme = 0` and `SystemUsesLightTheme = 0` into `Users\Default\NTUSER.DAT` from `SetupComplete.cmd` so new user accounts start in dark mode. On by default.

Undo: Turn off the switch before building.

### Pause updates during OOBE

Sets `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU\NoAutoUpdate = 1` in the `specialize` pass of `autounattend.xml` so Setup does not download updates during OOBE. `SetupComplete.cmd` deletes that value at first boot unless the Turn off Windows Update group is selected. On by default.

Undo: Turn off the switch before building.

### Inject system drivers

Exports third-party drivers from the running PC into `%LocalAppData%\WindowCraft\iso\drivers` and keeps the newest driver per INF name. `SCSIAdapter` and `HDC` drivers go into `sources\boot.wim` index 2, and all other exported drivers go into the chosen edition of `install.wim`.

Undo: Turn off the switch before building.

Note: Requires administrator rights.

### Bundle selected applications

Copies the running `windowcraft.exe` and a `profile.json` holding the apps ticked on the Applications page into `sources\$OEM$\$$\Setup\Scripts\WindowCraft`. Adds `FirstLogonCommands` in `autounattend.xml` to run `windowcraft.exe --config ... --run`, `windowcraft.exe --purge-data`, and `rd /s /q` on that folder after first logon.

Undo: Turn off the switch before building.

### ISO size limit (MB)

Sets an optional size ceiling in megabytes (1 MB = 1,000,000 bytes). Leave it empty for no limit. When a finished ISO is larger than the limit, WindowCraft keeps it at `%LocalAppData%\WindowCraft\iso\oversized.iso` and shows Publish without the limit in the banner at the top of the page.

Undo: Clear the text box before building.

## Updates, recipe, and component list

### Updates (.cab, .msu)

Click Add to pick `.cab` or `.msu` update files to integrate into the mounted image before any group removal runs. Click the close icon on a row to remove a file from the list.

During the build, WindowCraft copies each update into `%LocalAppData%\WindowCraft\iso\updates`, checks its SHA-256 before and after copying, orders servicing stack updates (files with `ssu` in the name) first, and runs up to 3 passes until all updates are applied. The work volume must have free space of at least 3 times the total update size in addition to 2 times the source ISO size.

Undo: Remove the update from the list before building.

### Recipe

Click Save to write the current build settings to a portable JSON file (`windowcraft-recipe.json` by default). The saved file stores `format` (`1`), `mode`, `base`, `groups`, `disable_only`, `options`, `compression`, `iso_size_limit_bytes`, and `updates`, with empty `source_iso`, `edition`, and `output` fields so it works on another PC.

Click Load to read a recipe JSON file and apply its settings to the page. Unknown or retired fields are rejected with an error that names the field.

The repository includes a sample recipe at `crates/windowcraft-iso/catalog/recipes/minimal-cd.json`. It uses Custom mode starting from Core with all 57 groups, Recovery ESD compression, Turbo, Compact installation, Remove leftover data, Leave out the .NET 3.5 files, Shrink boot.wim, and a size limit of `700000000` bytes (700 MB). There is no guarantee that the resulting ISO fits under 700 MB or boots on every Windows 11 build.

Changes: Save writes the chosen `.json` file.

Undo: Delete the saved `.json` file, or pick another mode and options on the page.

### Component list

Click Export (available after Open reads the editions) to mount the chosen edition read-only and write a UTF-8 text file (`windows-components.txt` by default, no BOM) listing its provisioned AppX packages, CBS packages, capabilities, optional features, services from `ControlSet001\Services`, and top-level `Windows\WinSxS` folder sizes sorted largest first. The temporary work directory is removed when the export finishes.

Changes: Writes the chosen `.txt` file.

Undo: Delete the exported `.txt` file.

Note: Requires administrator rights.

## 6. Export

### Build ISO

Runs preflight checks, builds the modified image across 13 stages, writes a bootable ISO, and saves `report.json` next to the ISO. Click Browse to pick a save path (defaults to `Windows11-WindowCraft.iso`).

Preflight checks run before any work starts:

1. WindowCraft is running as administrator.
2. The work folder `%LocalAppData%\WindowCraft\iso` is on an NTFS volume.
3. Free space on the work volume is at least 2 times the source ISO size plus 3 times the total update size.
4. A verified `dism.exe` is present and new enough for the image build (DISM build `26100` or newer is required for image build `26100` or newer).
5. The source ISO exists, has `sources\install.wim` or `sources\install.esd`, has no split `sources\install.swm`, holds the chosen edition index, and is not a Windows Server edition.
6. The recipe is valid and every listed update file exists.

Build stages:

1. Preflight checks and cleanup of stale hives or mount points.
2. Mount source ISO and copy its files into `work\media`.
3. Export the chosen edition to `work\stage\install.wim` and remove `sources\install.*` from `work\media`.
4. Mount `work\stage\install.wim` read-write (if Inject system drivers is on, system drivers are exported first).
5. Integrate `.cab` and `.msu` updates (SSU first, up to 3 passes).
6. Apply selected removal groups, `.NET 3.5` if enabled, driver injection into `install.wim`, and offline registry hive edits.
7. Run component cleanup (without `/ResetBase` in Lite mode, with `/ResetBase` when Reset component store is selected outside Lite), payload path removals, `WinSxS` trim, and leftover data cleanup.
8. Commit and unmount `work\stage\install.wim`.
9. Service `sources\boot.wim` index 2 (hardware-check bypass registry keys, storage drivers, `Winpeshl.ini` and `wc-setup.cmd` when needed, and optional Shrink boot.wim).
10. Export the committed image to `work\media\sources\install.esd` or `install.wim` with the chosen Final compression.
11. Write `autounattend.xml`, `sources\ei.cfg`, `SetupComplete.cmd`, optional bundled apps, and remove `sources\sxs` when requested.
12. Write the bootable ISO with WindowCraft's own writer (`UDF 1.50` and `ISO 9660` with El Torito boot for BIOS and UEFI on x64, UEFI only on ARM64, volume label `WIN11`, no `oscdimg` or WinGet required) and compute its SHA-256.
13. Write `report.json` next to the ISO and inside the work folder with stage times, per-group counts, warnings, deferred items, sizes, and the ISO SHA-256 (the completion notice also shows the SHA-256). Delete work files unless Keep work files is on.

Cancel stops only between stages and never interrupts an active mount or commit. Checkpoints are saved to `work\build.json` after each stage.

`autounattend.xml` never configures disks (`DiskConfiguration` and `WillWipeDisk` are absent) and has no user accounts, passwords, product keys, `AutoLogon`, or EULA acceptance. It pins image index `1`, sets `<Compact>true</Compact>` when Compact installation is on, sets `<DynamicUpdate><WillShowUI>OnError</WillShowUI></DynamicUpdate>`, hides the OEM registration page, and turns off Chat auto-install.

Changes: Writes the target `.iso` file, `report.json` next to it, and temporary files in `%LocalAppData%\WindowCraft\iso`.

Undo: Delete the created `.iso` and `report.json` files.

Note: Requires administrator rights, an opened ISO, and an output path.

### Keep work files

Leaves the extracted media tree, working WIM, `build.json`, and `report.json` inside `%LocalAppData%\WindowCraft\iso` after a build finishes. Off by default. Keeping work files takes several GB of disk space.

Undo: Turn off the switch before building, or clean ISO Studio work files in the Cleaner tab of [System & Gaming Inspector](inspector.md).

### Write to USB drive

Holds the Find Drives button and lists eligible USB drives with an Erase and Write button on each row. Find Drives lists only physical USB drives between 8 GB and 2048 GB with at most 8 partitions that do not host Windows or the system drive letter.

Changes: Find Drives only reads disk properties.

### Erase and Write

Builds the configured media tree without writing an ISO file, wipes the selected USB drive, formats it as a single GPT FAT32 partition labeled `WIN11` (capped at 32 GB), copies the media onto the stick, and removes the work media tree afterwards.

WindowCraft asks for confirmation ("Erase disk <number>?") and re-checks the drive's model, size, and serial number or MBR/GPT disk ID right before wiping. If `sources\install.esd` is larger than 3.8 GB, WindowCraft converts it to `sources\install.wim`. If `sources\install.wim` is larger than 3.8 GB, WindowCraft splits it into `install.swm` files before copying.

Changes: Destroys all partitions and data on the selected USB drive and writes the configured Windows 11 installation media to it.

Undo: Not reversible.

Note: Requires administrator rights and an opened ISO. Drives with no serial number and no partition table are rejected for safety.
