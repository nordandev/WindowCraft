<!-- Made by Nordan -->

# ISO Studio

ISO Studio opens a Windows 11 ISO, edits the chosen edition offline, and writes a new bootable ISO or a USB drive. Every removal and registry change happens inside the mounted image through the DISM API, offline registry hives, and protected file removal before the output media is created.

Work files and downloaded ISOs live in `%LocalAppData%\WindowCraft\iso`.

## Resume and recovery banner

When an earlier build left `build.json` in `%LocalAppData%\WindowCraft\iso`, a banner appears at the top of the page.

### Resume

Resume continues from the last checkpoint in `build.json` once all images are unmounted. Check the original mode, groups and options in the dialog. You can change the output path, compression and Keep work files where the saved stage allows them. The dialog also shows whether you want to remove the size limit.

Changes: Continues writing work files in `%LocalAppData%\WindowCraft\iso`, the output ISO, and `report.json`.

Undo: Delete the created `.iso` file and clean ISO Studio work files in the Cleaner tab of [System & Gaming Inspector](inspector.md).

### Clean up

Unloads stale `WC<pid>_*` offline registry hives, discards any mounted image under `mount` or `boot_mount` with `dism.exe /Unmount-Image /Discard`, and clears orphaned DISM mount points. WindowCraft asks for confirmation first. If the build stopped while `install.wim` was mounted, Clean up discards the uncommitted image changes and resets the checkpoint to the exported working image so Resume can continue from the mount step.

Changes: Unmounts discarded images, unloads stale hives, and updates `build.json` in `%LocalAppData%\WindowCraft\iso`.

Undo: The source ISO is untouched. Start a new build or click Resume.

### Publish without the limit

Publishes the staged `%LocalAppData%\WindowCraft\iso\oversized.iso` to the confirmed output path and writes `report.json`. When the destination is on another volume, WindowCraft writes the whole file beside its destination and checks its length before replacing any existing file.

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

Paste a direct Windows 11 ISO link. Enter the expected SHA-256 if you have one. Click Download to save the image as `%LocalAppData%\WindowCraft\iso\Win11.iso` and use it as the source. WindowCraft reports whether it checked a hash. Canceling a download or getting a hash mismatch leaves any previous image in place.

Changes: Writes `%LocalAppData%\WindowCraft\iso\Win11.iso`.

Undo: Delete `Win11.iso` manually or clean ISO Studio work files in the Cleaner tab of [System & Gaming Inspector](inspector.md).

## 2. Edition

Open reads the editions in `sources\install.wim` or `sources\install.esd`. Pick the edition by name, architecture and build. Changing the source clears this list. WindowCraft ignores results from an earlier file and checks the chosen edition again when building.

Changes: Exports only the chosen edition into the new install image, pins `/IMAGE/INDEX` to `1` in `autounattend.xml`, writes `sources\ei.cfg` with the `Retail` channel and `VL = 0`, and deletes `sources\PID.txt`.

If the image has no valid edition ID, WindowCraft omits the `[EditionID]` section in `sources\ei.cfg`. Setup still selects image index `1`.

Undo: Select another edition before building or writing.

Note: Defaults to Windows 11 Pro (`Professional`) when present, or the first listed edition otherwise. Windows Server editions are rejected during preflight.

## 3. Build mode

Pick one of three build modes. Changing any group checkbox while Lite or Core is selected switches the mode to Custom with that group list.

### Lite

Lite selects 38 groups across Apps, System parts, Privacy and Setup. It removes some built-in apps, Microsoft Edge and OneDrive setup. It limits telemetry and ads. Windows Update, Defender and WinRE stay in the image. Component cleanup runs without `/ResetBase`. Both Lite and Core keep Windows hardware requirements and automatic device encryption at their defaults.

Undo: Select another build mode before building.

### Core

Core selects the 38 Lite groups plus all 6 Servicing groups. It resets the component store with `/ResetBase`, truncates `winre.wim`, turns off Windows Update and Defender, trims `Windows\WinSxS` and removes optional packages. The page asks for confirmation because these changes can prevent future updates, recovery and repair.

Undo: Select another build mode before building.

Note: A Core image cannot receive Windows updates or be repaired, and it has no antivirus.

### Custom

Choose from 56 groups. Lite and Core both leave 12 groups unselected. Four cover Windows Terminal, Paint, Camera and WebView2. The eight marked Custom only cover six System files groups and two separate Setup options for hardware checks and automatic device encryption. The Start from buttons reset the list to Nothing, Lite or Core.

Undo: Select another build mode or another Start from preset before building.

## 4. What the image loses

The page shows the number selected across 56 groups in 6 categories.

Review the list in the confirmation dialog before building or resuming. Groups that prevent updates or repair carry the `no updates` tag. The dialog also lists any request to skip hardware checks or turn off automatic device encryption.

Recall, Turn off Windows Update, Turn off Microsoft Defender and Printing have a `Disable only` button when selected. This option keeps the files and packages while applying the service, feature and policy settings. New Lite recipes turn it on for Recall. Loaded recipes keep the choices saved in the file.

Hardware-check bypass writes its `LabConfig` values into the offline `SYSTEM` hive of `boot.wim` index 2 and of the Windows image. When any selected group trims `Windows\WinSxS` or removes System files (Custom only) payloads, WindowCraft also writes `Windows\System32\Winpeshl.ini` and `wc-setup.cmd` into `boot.wim` index 2 so Windows Setup launches the classic `sources\setup.exe`.

The following tables list the groups in catalog order.

### Apps (31 groups)

Lite and Core each select 28 of these groups. Windows Terminal, Paint and Camera are optional. Older recipes that listed Dev Home skip it to preserve Windows Advanced Settings.

| Group | Modes | What it does |
| --- | --- | --- |
| Copilot | Lite, Core | Removes the Copilot app and turns Copilot and the Edge sidebar off by policy. |
| New Outlook | Lite, Core | Removes the new Outlook app and stops Windows Update from installing it again. Requires Block app reinstalls. |
| Microsoft Teams | Lite, Core | Removes Teams and blocks silent installation. On builds before Windows 11 23H2, it also hides the Chat button. |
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
| Empty Start menu | Lite, Core | Requests an empty initial layout. Windows 11 24H2 with KB5062660 and later supports [applying it once](https://learn.microsoft.com/en-us/windows/configuration/start/layout) so later sign-ins keep your pins. |
| Block app reinstalls | Lite, Core | Requests that Windows Update leave New Outlook uninstalled. |

### Setup (4 groups)

| Group | Modes | What it does |
| --- | --- | --- |
| Skip hardware checks | Custom | Changes the setup checks for TPM, Secure Boot, CPU, RAM and disk space. This can leave Windows on unsupported hardware. |
| No reserved storage | Lite, Core | Turns off reserved storage so Windows does not set aside about 7 GB for updates. |
| No automatic encryption | Custom | Prevents automatic device encryption. The new installation can leave data unencrypted. |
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

Enables `NetFx3` offline from `sources\sxs` if the image has that optional feature. WindowCraft checks the resulting state. Windows 11 build 28000 and newer use a separate [.NET Framework 3.5 installer](https://learn.microsoft.com/en-us/dotnet/framework/install/dotnet-35-windows-11).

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

WindowCraft requests dark colors in `autounattend.xml`. It writes `AppsUseLightTheme = 0` and `SystemUsesLightTheme = 0` in the default user profile at setup and again in the first user's profile at sign-in. The taskbar may stay light until the next sign-in. Dark mode is on by default.

Undo: Turn off the switch before building.

### Pause updates during OOBE

This option is on by default. During `specialize`, Setup sets `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU\NoAutoUpdate = 1` only if that value is absent. A marker called `WindowCraftOobePause` under `HKLM\SYSTEM\Setup` identifies the temporary value. Selecting Turn off Windows Update skips the temporary pause and keeps the group's policy. The Default mode in WindowCraft cannot reverse all changes made by this group.

`SetupComplete.cmd` removes the temporary value. [Windows Setup can skip this script with an OEM product key](https://learn.microsoft.com/en-us/windows-hardware/manufacture/desktop/add-a-custom-script-to-windows-setup?view=windows-11). The first logon command tries to remove the value again before installing any bundled apps. This step [requires administrator rights](https://learn.microsoft.com/en-us/windows-hardware/customize/desktop/unattend/microsoft-windows-shell-setup-firstlogoncommands). If neither command runs, updates can stay paused. Deferred package removals still depend on `SetupComplete.cmd`.

Undo: Turn off the switch before building.

### Inject system drivers

Exports third-party drivers from this PC into `%LocalAppData%\WindowCraft\iso\drivers`. Separate driver packages can have the same INF name. WindowCraft keeps their folder paths and records the INF hashes and destinations in `report.json`. Storage drivers from the `SCSIAdapter` and `HDC` classes go into both Windows Setup and the installed system. The other drivers go into the selected Windows image. Check the architecture and any warnings about missing storage drivers before using the media on other hardware. A full disk or a cancellation stops the export. An unreadable driver produces a warning in the report.

Undo: Turn off the switch before building.

Note: Requires administrator rights.

### Bundle selected applications

When apps are selected, the media includes `windowcraft.exe` and an apps-only `profile.json` under `sources\$OEM$\$$\Setup\Scripts\WindowCraft`. The first logon command waits for installation before removing those two files. It leaves existing WindowCraft data alone. WinGet needs an internet connection to download the apps. ISO Studio checks that each selected app has a WinGet ID before building the media.

ISO Studio copies the running WindowCraft executable into the image. Use WindowCraft for x64 when bundling apps for an x64 image. [Windows 11 on Arm](https://learn.microsoft.com/en-us/windows/arm/apps-on-arm-x86-emulation) can also run the x64 build. The check applies to new and resumed builds that still need to copy the profile.

If you plan to enter audit mode with Ctrl+Shift+F3, leave the app selection empty and apply the profile after setup. Windows can run [first logon commands](https://learn.microsoft.com/en-us/windows-hardware/manufacture/desktop/add-a-custom-script-to-windows-setup) under the temporary administrator account. That can consume the bundled profile before the intended user signs in.

Undo: Turn off the switch before building.

### ISO size limit (MB)

Sets an optional size ceiling in megabytes (1 MB = 1,000,000 bytes). Leave it empty for no limit. When a finished ISO is larger than the limit, WindowCraft keeps it at `%LocalAppData%\WindowCraft\iso\oversized.iso` and shows Publish without the limit in the banner at the top of the page.

Undo: Clear the text box before building.

## Updates, recipe, and component list

### Updates (.cab, .msu)

Choose Add to select `.cab` or `.msu` files. ISO Studio records each file's SHA-256 when you select it or load the recipe. Wait for the checks to finish. If a file changes after selection, remove it and select it again only after you verify the new file.

The builder checks the selected hashes again when starting or resuming and checks the staged copies under `%LocalAppData%\WindowCraft\iso\updates`. It integrates updates before removing groups. It processes servicing stack updates (files with `ssu` in the name) first and makes up to three passes.

Undo: Remove the update from the list before building.

### Recipe

Click Save to write the current build settings to a portable `.json` file (`windowcraft-recipe.json` by default). Keep the recipe outside the work folders and separate from `report.json`. The file stores `format` (`1`), `mode`, `base`, `groups`, `disable_only`, `options`, `compression`, `iso_size_limit_bytes` and `updates`. The `source_iso`, `edition` and `output` fields are empty so you can use the recipe on another PC.

Click Load to read a recipe JSON file and apply its settings to the page. Unknown or retired fields are rejected with an error that names the field.

The sample recipe [minimal-cd.json](../../crates/windowcraft-iso/catalog/recipes/minimal-cd.json) selects 54 groups. It leaves hardware checks and automatic device encryption unchanged. It uses Recovery ESD, Turbo, Compact installation, removal of leftover data and .NET 3.5 files, a smaller boot image and a 700,000,000-byte limit. The resulting size depends on the source image.

Changes: Save writes the chosen `.json` file.

Undo: Delete the saved `.json` file, or pick another mode and options on the page.

### Component list

After opening an ISO, click Export and choose a separate `.txt` file outside the work folders. ISO Studio checks the selected edition again, mounts it read-only and writes `windows-components.txt` by default. It lists provisioned AppX packages, CBS packages, capabilities, optional features, services from `ControlSet001\Services` and top-level `Windows\WinSxS` folder sizes from largest to smallest. It uses UTF-8 without a BOM and removes its temporary folder after export.

Changes: Writes the chosen `.txt` file.

Undo: Delete the exported `.txt` file.

Note: Requires administrator rights.

## 6. Export

### Build ISO

Runs preflight checks, builds the modified image in 13 stages, writes a bootable ISO and saves `report.json` next to it. Click Browse to pick a save path (defaults to `Windows11-WindowCraft.iso`). If `report.json` already exists, ISO Studio checks that it can read it as a WindowCraft build report before replacing it. Move any unrelated file or choose another output folder.

Preflight checks the following conditions before starting.

1. WindowCraft is running as administrator.
2. The work folder `%LocalAppData%\WindowCraft\iso` is on an NTFS volume.
3. The work volume needs twice the source ISO size plus three times the total update size. Allow one more copy of the source ISO if the output shares that volume or you set a size limit. USB builds that only prepare the media files skip this extra allowance.
4. A verified `dism.exe` is present and new enough for the image build (DISM build `26100` or newer is required for image build `26100` or newer).
5. The source ISO exists, has `sources\install.wim` or `sources\install.esd`, has no split `sources\install.swm`, holds the chosen edition index, and is not a Windows Server edition.
6. The recipe is valid and every update matches its recorded hash.
7. The output cannot overwrite the source or a staged build file, even through a path alias. WindowCraft checks free space on the output volume and checks again with the exact image size before writing or copying the ISO.

ISO Studio mounts images with `dismapi.dll` from System32, even when it uses a newer `dism.exe` from the Windows ADK. For image builds starting at 26100, the build log and report warn if that library is older than 26100 or its version cannot be read. If a mount fails, keep the Windows error code and the version details with your report.

The build has 13 stages.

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
12. Write the new image to a temporary file before replacing the output. The writer uses UDF 1.50 and ISO 9660, El Torito for BIOS and UEFI on x64, and UEFI on ARM64. The volume label is `WIN11`. Compute SHA-256 for the result.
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

Builds the media tree and prepares any large install image before formatting the selected drive. The new GPT layout has a single FAT32 partition labeled `WIN11`, capped at 32 GB.

WindowCraft asks you to confirm the disk number. If `sources\install.esd` exceeds 3.8 GB, it converts it to a WIM. It splits a large WIM into `install.swm` files before erasing the drive. Immediately before writing, WindowCraft checks the disk identity again and checks for cancellation. After erasure starts, canceling cannot restore the original data.

Changes: Destroys all partitions and data on the selected USB drive and writes the configured Windows 11 installation media to it.

Undo: Not reversible.

Note: Requires administrator rights and an opened ISO. Drives with no serial number and no partition table are rejected for safety.
