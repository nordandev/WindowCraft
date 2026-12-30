<!-- Made by Nordan -->

# System & Gaming Inspector

System & Gaming Inspector lets you check and adjust PCIe interrupt settings, GPU display flags, kernel timer resolution, startup entries, cache folders, and DNS latency. You can also inspect individual items from anywhere in the app with the X-Ray Inspector drawer.

## MSI Mode

### PCIe device interrupt priority and MSI mode

Lists PCIe devices in the GPU, NVMe (`stornvme` or NVM controller), Network, and USB controller classes from `HKLM\SYSTEM\CurrentControlSet\Enum\PCI`. Each row has an interrupt priority dropdown (Undefined, Low, Normal, High) and an MSI mode switch. Every change applies immediately inside its own [Time Machine](time-machine.md) session.

Changes: Sets `HKLM\SYSTEM\CurrentControlSet\Enum\PCI\<instance>\Device Parameters\Interrupt Management\MessageSignaledInterruptProperties\MSISupported` (`DWord`: `1` on, `0` off) and `...\Affinity Policy\DevicePriority` (`DWord`: `0` = Undefined, `1` = Low, `2` = Normal, `3` = High).

Undo: Toggle the switch back, pick the previous priority, or roll back the session in [Time Machine](time-machine.md).

Note: Requires administrator rights. Changes take effect after a restart.

## Display

### Hardware-accelerated GPU scheduling

Turns Windows Hardware-accelerated GPU scheduling (`HwSchMode`) on or off in the graphics driver configuration.

Changes: Sets `HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers\HwSchMode` to `2` (on) or `1` (off).

Undo: Flip the switch back or roll back the session in Time Machine.

Note: Requires administrator rights and a restart to take effect.

### Variable refresh rate

This switch turns per-user DirectX variable refresh rate optimization for games on or off. It edits only the `VRROptimizeEnable` key inside `DirectXUserGlobalSettings` and leaves other keys in that value untouched.

Changes: Sets `VRROptimizeEnable=1` (on) or `VRROptimizeEnable=0` (off) inside `HKCU\Software\Microsoft\DirectX\UserGpuPreferences\DirectXUserGlobalSettings`.

Undo: Flip the switch back or roll back the session in Time Machine. Rollback restores only the `VRROptimizeEnable` key.

### Optimizations for windowed games

This switch turns flip-model presentation for DirectX 10 and DirectX 11 windowed games on or off. It edits only the `SwapEffectUpgradeEnable` key inside `DirectXUserGlobalSettings` and leaves other keys in that value untouched.

Changes: Sets `SwapEffectUpgradeEnable=1` (on) or `SwapEffectUpgradeEnable=0` (off) inside `HKCU\Software\Microsoft\DirectX\UserGpuPreferences\DirectXUserGlobalSettings`.

Undo: Flip the switch back or roll back the session in Time Machine. Rollback restores only the `SwapEffectUpgradeEnable` key.

### Auto HDR

This switch turns automatic HDR tone-mapping for SDR DirectX games on HDR displays on or off. It edits only the `AutoHDREnable` key inside `DirectXUserGlobalSettings` and leaves other keys in that value untouched.

Changes: Sets `AutoHDREnable=1` (on) or `AutoHDREnable=0` (off) inside `HKCU\Software\Microsoft\DirectX\UserGpuPreferences\DirectXUserGlobalSettings`.

Undo: Flip the switch back or roll back the session in Time Machine. Rollback restores only the `AutoHDREnable` key.

### Fullscreen optimizations

Controls GameConfigStore fullscreen optimization flags for the current user.

Changes: Sets `HKCU\System\GameConfigStore\GameDVR_FSEBehaviorMode` to `0` (on) or `2` (off). Also removes `HKCU\System\GameConfigStore\GameDVR_HonorUserFSEBehaviorMode` when on, or sets it to `1` when off.

Undo: Flip the switch back or roll back the session in Time Machine.

### Kernel Timer

Shows the Current, Finest (Maximum resolution), and Coarsest (Minimum resolution) Windows kernel timer periods in milliseconds. Check this section to see the active timer resolution on your PC. WindowCraft reads the values from `NtQueryTimerResolution` in `ntdll.dll`.

Changes: None (read-only).

## Autoruns

### Startup entries

Scans four startup locations in parallel so you can see what launches with Windows and turn entries on or off without deleting them. WindowCraft checks embedded and catalog Authenticode signatures offline. Each row shows a green dot for a trusted signature or an amber dot otherwise, next to the publisher name, Unsigned, or COM handler. Every switch change records a [Time Machine](time-machine.md) snapshot.

Each switch updates the corresponding startup source.

- Run key: writes a 12-byte binary flag (`0x02` on, `0x03` off) under `Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run` in `HKLM` or `HKCU` for entries from `Run` and `RunOnce`.
- Startup folder: writes a 12-byte binary flag under `Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder` in `HKLM` (for `ProgramData`) or `HKCU` (for user `AppData`).
- Task Scheduler covers the root and its subfolders except the `\Microsoft\Windows` tree.
- Services include automatic, delayed automatic and disabled entries. A trusted Microsoft publisher identifies Microsoft services. The path alone does not. Re-enabling a service uses the previously recorded delay when available. WindowCraft locks protected services including `RpcSs`, `DcomLaunch`, `LSM`, `BFE`, `mpssvc`, `WinDefend` and `ProfSvc`.

Undo: Toggle the switch back or roll back the session in Time Machine.

Note: Requires administrator rights for machine-wide `HKLM` keys, system tasks, and services.

## Cleaner

### Scan

Checks the 17 built-in cache targets and searches `%AppData%` and `%LocalAppData%` for potentially orphaned folders in parallel. Run Scan first to inspect file counts and sizes before deleting anything. WindowCraft never follows junctions or symbolic links during a scan.

Changes: None (read-only).

### Clean Selected

Deletes files inside the built-in targets and reviewed orphan folders you checked. Root folders stay in place. WindowCraft skips locked files and reparse points. It also skips targets reached through junctions or symbolic links. Review the skipped count in the job result.

Changes: Deletes files inside the checked directories from the table below, plus any checked folders under Possibly Orphaned Folders.

Undo: Not reversible.

The table below lists the 17 built-in targets.

| Target | Folders | Note |
| --- | --- | --- |
| User temporary files | `%TEMP%` | Keeps `remoteIpMoProxy_*` PowerShell modules |
| System temporary files | `%SystemRoot%\Temp` | Keeps the same PowerShell modules. Protected files require administrator rights. |
| CBS and DISM logs | `%SystemRoot%\Logs\CBS`, `%SystemRoot%\Logs\DISM` | Requires administrator rights |
| Minidump files | `%SystemRoot%\Minidump` | Requires administrator rights |
| Delivery Optimization cache | `%SystemRoot%\ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache` | System group; requires administrator rights |
| NVIDIA shader cache | `%LOCALAPPDATA%\NVIDIA\DXCache`, `%LOCALAPPDATA%\NVIDIA\GLCache` |  |
| AMD shader cache | `%LOCALAPPDATA%\AMD\DxCache`, `%LOCALAPPDATA%\AMD\GLCache`, `%LOCALAPPDATA%\AMD\DxcCache` |  |
| Intel shader cache | `%LOCALAPPDATA%\Intel\ShaderCache` |  |
| DirectX shader cache | `%LOCALAPPDATA%\D3DSCache` |  |
| Cargo registry cache | `%USERPROFILE%\.cargo\registry\cache`, `%USERPROFILE%\.cargo\git\db` |  |
| npm cache | `%LOCALAPPDATA%\npm-cache` |  |
| pnpm store cache | `%LOCALAPPDATA%\pnpm\store` |  |
| pip cache | `%LOCALAPPDATA%\pip\Cache` |  |
| uv package cache | `%LOCALAPPDATA%\uv\cache` |  |
| NuGet package cache | `%USERPROFILE%\.nuget\packages` |  |
| Go build and module cache | `%LOCALAPPDATA%\go-build`, `%USERPROFILE%\go\pkg\mod\cache` |  |
| ISO Studio work files | `%LOCALAPPDATA%\WindowCraft\iso` | Skipped while an ISO is open in ISO Studio in this run of WindowCraft or a WIM image is mounted under `iso\mount`. Also deletes `Win11.iso` downloaded by ISO Studio |

### Possibly Orphaned Folders

Lists direct subfolders in `%AppData%` and `%LocalAppData%` that are plain folders (not links) and do not match an installed program or the keep list (`microsoft`, `packages`, `temp`, `windowcraft`, `programs`, `nvidia`). Review this section after Scan if you want to clear leftover app folders. Entries are never preselected.

Changes: Deletes checked folders and any non-junction files inside them.

Undo: Not reversible.

Note: Review every folder manually before cleaning. A folder name alone does not prove an application is uninstalled.

## DNS Benchmark

### Run Benchmark

Measures DNS response speed across all 8 built-in DNS providers at the same time over UDP port 53, TCP port 53, and DNS-over-HTTPS. The result shows which resolver answers fastest on your network, which is worth knowing before you change the DNS setting. WindowCraft sends 6 rounds of DNS A-record queries across 5 domains (`example.com`, `www.microsoft.com`, `www.wikipedia.org`, `github.com`, `cloudflare.com`), with a 2-second timeout per query. The minimum, average and jitter describe successful replies for each protocol. The failure count covers all protocols. The combined score includes each failed query as a 2,000 ms timeout. A server with no replies cannot win.

Changes: None. This test runs read-only network queries. To apply a DNS provider, use DNS server in [Tweaks & Privacy](tweaks.md).

## X-Ray Inspector

### X-Ray Inspector drawer

Opens on the right side of the window to show the exact settings and details behind an item. Use it before running a tweak or feature to verify what it changes, or after applying a tweak to undo it. You can open the drawer by clicking the eye icon on any application, tweak, feature, or AppX package, by picking an item from global search (Ctrl+K or Ctrl+F), or by passing `--inspect <tweak-id>` on the command line. Close it with the close button, Escape, or by dragging and flicking the left grip to the right.

- Applications: shows the WinGet ID, Chocolatey ID, License (Open source or Proprietary), and homepage link.
- Tweaks: shows each registry key and service rule with its Current live value, Target value, Undo value (from your baseline snapshot when applied, or the catalog default), value kind, and Native Operations. Applied tweaks include an Undo This Tweak button, or the notice "This change cannot be undone automatically." if the tweak is irreversible.
- Features: lists `DismEnableFeature` components, registry entries, and native operations.
- AppX packages: shows the Package identifier, Store ID (or none), and any dependency warning.

Undo: Apply the tweak again if you clicked Undo This Tweak.
