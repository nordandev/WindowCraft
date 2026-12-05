<!-- Made by Nordan -->
# WindowCraft 2.0.0

ISO Studio is rebuilt as an offline Windows 11 image builder with its own ISO writer. The release also has a Windows Update mode that stays on the installed version, 9 new tweaks, 2 new display toggles and 5 new cleaner targets.

## ISO Studio

ISO Studio now modifies the chosen Windows 11 edition offline before creating the ISO or USB media, using the DISM API, offline registry hives, and protected file removal instead of relying on first-boot scripts for removals.

Three build modes control what the image loses across 57 removal groups in 6 categories:

- Lite (41 groups): removes built-in apps, Microsoft Edge, and OneDrive setup, turns off telemetry and ads, and writes the hardware-check bypass. Windows Update, Microsoft Defender, and WinRE keep working, and component cleanup runs without `/ResetBase`.
- Core (47 groups): adds 6 irreversible Servicing groups (component store reset with `/ResetBase`, zero-byte `winre.wim`, Windows Update off, Microsoft Defender off, `Windows\WinSxS` trimmed to a boot whitelist, and optional packages removed). For throwaway virtual machines only; the page shows a warning and building asks for confirmation.
- Custom: every group can be ticked individually from Nothing, Lite, or Core, including 6 Custom-only System files groups (32-bit app support, .NET Framework, input method editors, speech and OCR, printing, and wallpapers, sounds, and Help). Changing any group checkbox while Lite or Core is selected switches to Custom with that list.

Four groups (Recall, Turn off Windows Update, Turn off Microsoft Defender, and Printing) have a Disable only chip that turns off services, features, and policies instead of deleting packages or payloads. Groups that stop updates carry a `no updates` tag and trigger a confirmation prompt before the build starts. Hardware-check bypass writes into the offline `SYSTEM` hive of `boot.wim` index 2 and of the Windows image; groups that trim `WinSxS` or remove System files payloads add `Winpeshl.ini` to `boot.wim` so Setup launches classic `sources\setup.exe`.

Source handling now supports downloading the latest Windows 11 ISO directly from `microsoft.com` (choose x64 or ARM64, click Find languages, pick a language, and click Download; if Microsoft blocks the network with code `715-123130`, paste a direct link instead), opening a local ISO without copying it first, or downloading from a direct URL with an optional SHA-256 check.

New build capabilities:

- Options: Final compression (Recovery ESD, Maximum WIM, Fast WIM), Turbo (up to 8 copy threads; the working image uses fast compression in Core mode or when Fast WIM is chosen), Compact installation, Remove leftover data, Turn on .NET 3.5, Leave out the .NET 3.5 files (`sources\sxs`), Shrink `boot.wim`, Local account setup, Dark mode by default, Pause updates during OOBE (lifted by `SetupComplete.cmd` unless Windows Update stays off), Inject system drivers, Bundle selected applications, Keep work files, and ISO size limit (MB).
- Updates (`.cab`, `.msu`): integrated before any removal in SSU-first order over up to 3 passes, copied into the work folder with SHA-256 verification.
- Portable recipes: Save and Load JSON recipes without local source, edition, or output paths. Unknown or retired fields are rejected with the field name. A sample `crates/windowcraft-iso/catalog/recipes/minimal-cd.json` recipe targets an ISO under 700 MB (Custom from Core, all 57 groups, 700,000,000-byte limit) with no guarantee that it fits or boots.
- Component list: exports provisioned AppX packages, CBS packages, capabilities, optional features, services, and `WinSxS` top-level folder sizes of the chosen edition to a UTF-8 text file from a read-only mount.
- Preflight, checkpoints, and recovery: preflight checks administrator rights, NTFS on the work volume, free space (2x ISO plus 3x updates), a verified `dism.exe` new enough for the image build, no split `install.swm`, and no Windows Server editions. Builds run across 13 stages with checkpoints in `build.json`. Cancel stops only between stages, never during mount or commit. Interrupted builds show Resume, orphaned mounts show Clean up (which discards the mount so Resume can continue from the mount step), and an ISO above the size limit waits in the work folder with Publish without the limit.
- Native ISO writer and reports: WindowCraft writes UDF 1.50 / ISO 9660 images with El Torito boot (BIOS and UEFI on x64, UEFI only on ARM64, volume label `WIN11`) directly in Rust; `oscdimg` and WinGet are no longer used. Each build writes `report.json` next to the ISO with stage times, per-group counts, warnings, sizes, and the ISO SHA-256 (also shown in the notice). USB export builds the media tree without an ISO and writes GPT FAT32 with `install.esd` conversion and `install.wim` splitting above 3.8 GB.
- Answer file rules: `autounattend.xml` has no disk configuration, user accounts, passwords, product keys, `AutoLogon`, or EULA acceptance. It pins image index `1`, writes `<Compact>true</Compact>` when selected, sets `DynamicUpdate` `WillShowUI` to `OnError`, hides OEM registration, and disables Chat auto-install.

## Tweaks, presets, and fixes

Nine new tweaks are added across Essential, Advanced, and Preferences: Turn off Windows tips, ads, and suggestions; Turn off Search Highlights; Turn off Game DVR background recording; Turn off Fast Startup; Turn off Virtualization-Based Security (VBS) and Memory Integrity (with a caution notice); Seconds in the taskbar clock; Taskbar button combining (Always, When Full, Never); Title bar window shake; and Sudo for Windows (Disabled, New Window, Input Closed, Inline). Restore the previous Start menu layout is removed.

Presets are updated: Standard (now 14 tweaks) and Advanced (now 22 tweaks) use Turn off Windows tips, ads, and suggestions and Turn off Search Highlights instead of Block Microsoft Store suggestions in Start search. Advanced adds Turn off Game DVR background recording and drops Block automatic Razer software installation. Dev Home is removed from Default Removals (now 13 AppX packages).

Existing tweak fixes and catalog updates:

- Sticky Keys shortcut writes `REG_SZ` (`"506"` / `"58"`) instead of `REG_DWORD`.
- Network connectivity during Modern Standby writes `ACSettingIndex` and `DCSettingIndex` under `HKLM` instead of `HKCU`.
- Hidden files and folders in File Explorer restores `2` when turned off instead of `0`.
- Bing web results in Start menu search also clears or sets `DisableSearchBoxSuggestions` and restarts File Explorer.
- Detailed stop error screen no longer writes `DisableEmoticon`.
- Set background services to manual or disabled no longer modifies `DiagTrack` (handled by Turn off Windows telemetry), `SharedAccess`, or `StorSvc`, and disables `RemoteRegistry` and `RetailDemo` instead.
- Edge policies add Copilot sidebar, Startup Boost, and background mode (`HubsSidebarEnabled`, `StartupBoostEnabled`, `BackgroundModeEnabled`, `CopilotCDPPageContext`).
- Windows AI uses `WindowsAI` policies for Recall snapshots, Click to Do, Paint AI, Copilot, and Notepad AI.
- New warning notices are added to Turn off IPv6, Block automatic Razer software installation, Remove Microsoft Edge, Turn off `svchost.exe` process splitting, and Block Microsoft Store suggestions in Start search.

## Windows Updates

Windows Updates adds a fourth mode: Stay on this Windows version (security updates). It reads `DisplayVersion` from `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion` when applied and sets `TargetReleaseVersion` to that version, keeps hardware driver updates out, prevents restarts while a user is signed in, and keeps monthly security updates active.

## System & Gaming Inspector

The Display tab adds two toggles: Optimizations for windowed games (`SwapEffectUpgradeEnable`) and Auto HDR (`AutoHDREnable`). Variable refresh rate, Optimizations for windowed games, and Auto HDR each edit and roll back only their own `Key=Value` pair inside `DirectXUserGlobalSettings`.

The Cleaner tab adds 5 built-in targets (17 total): Delivery Optimization cache (in the System group), Intel shader cache, pnpm store cache, uv package cache, and Go build and module cache.

## Other changes

- One-Click Fixes, Reset Windows Update now re-registers 10 DLLs instead of 15. The 5 it leaves out no longer exist on Windows 11 24H2 (`mshtml.dll`, `jscript.dll`, `vbscript.dll`, `wucltux.dll`, `wuwebv.dll`).
- The user guide pages (`docs/guide/iso.md`, `docs/guide/updates.md`, `docs/guide/tweaks.md`, `docs/guide/inspector.md`) and `docs/VM-TEST-PLAN.md` are updated for 2.0.0.

## Tested

On 2026-12-05 in a Hyper-V virtual machine with Windows 11 Pro 26H2, build 26300, in Polish:

- A Lite build from the Polish 26300 ISO (8.9 GB) with Fast WIM compression took 37 minutes. It removed 1.09 GB, gave no warnings and wrote an 8.6 GB ISO labelled `WIN11`. The SHA-256 in `report.json` matched the file copied to the host. No mounted image and no loaded registry hive were left behind.
- That ISO booted a second virtual machine with UEFI and Secure Boot and no TPM. Setup did not ask for a product key or an edition and showed no hardware warning. With the network unplugged, "I don't have internet" let setup create a local account, and the privacy pages were skipped.
- On the installed system Microsoft Edge was gone, and Paint and Snipping Tool were still there. Microsoft Defender and the Windows Update service were running, and no policy that pauses updates was left behind.

The VM test found one bug, fixed before release: the build took the image language from the first language folder by name (`af-ZA`), not from the installed one. It affected only the Custom group for speech and OCR.

Not tested yet: a Core build, a Custom build, BIOS boot, writing to a USB drive (Hyper-V has no USB passthrough), `.cab` and `.msu` updates, and resuming a build that stopped. The download from Microsoft found the languages, but Microsoft refused the download link from the test network with code `715-123130`.
