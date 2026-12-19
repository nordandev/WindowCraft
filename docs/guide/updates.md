<!-- Made by Nordan -->

# Windows Updates

Windows Updates controls how Windows downloads and installs feature updates, quality updates, and hardware drivers. Choose one of four update modes to control restarts, update delays, version pinning, and driver updates.

## Page controls

### Active

This read-only badge appears next to the update mode that matches your current registry policies. Check it to see which policy is in effect before switching modes. WindowCraft reads `NoAutoUpdate` under `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU`, plus `TargetReleaseVersion` and `DeferFeatureUpdatesPeriodInDays` under `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate`, to determine the active mode.

### Apply

Writes the chosen update mode inside a [Time Machine](time-machine.md) snapshot session. Click Apply on any mode that is not active. WindowCraft applies that mode's registry values, service start types, and scheduled tasks together.

Changes: See the update mode entries below.

Undo: See the update mode entries below.

Note: Requires administrator rights. If Windows puts `BITS`, `wuauserv`, or `UsoSvc` back to another start type right after the change, WindowCraft reverts every registry, service, and task change from the session and reports an error.

## Update modes

### Default

Returns Windows Update to its standard schedule. Use Default when you want Windows to manage updates normally again. It removes the update policies that WindowCraft manages, restores the update services, and turns Windows Update scheduled tasks back on.

Changes: Removes 14 registry values. Under `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate`, removes `ExcludeWUDriversInQualityUpdate`, `DeferFeatureUpdates`, `DeferFeatureUpdatesPeriodInDays`, `DeferQualityUpdates`, `DeferQualityUpdatesPeriodInDays`, `ProductVersion`, `TargetReleaseVersion`, and `TargetReleaseVersionInfo`. Under `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU`, removes `NoAutoUpdate` and `NoAutoRebootWithLoggedOnUsers`. Also removes `HKLM\SOFTWARE\Policies\Microsoft\Windows\Device Metadata\PreventDeviceMetadataFromNetwork`, `HKLM\SOFTWARE\Policies\Microsoft\Windows\DriverSearching\DontSearchWindowsUpdate`, and `DeferFeatureUpdatesPeriodInDays` and `DeferQualityUpdatesPeriodInDays` under `HKLM\SOFTWARE\Microsoft\WindowsUpdate\UX\Settings`. Sets `wuauserv` to manual start and `UsoSvc` to delayed automatic start. BITS keeps delayed automatic start if Windows already uses it. Otherwise WindowCraft sets BITS to manual start. Enables scheduled tasks in `\Microsoft\Windows\InstallService`, `\Microsoft\Windows\UpdateOrchestrator`, `\Microsoft\Windows\UpdateAssistant`, `\Microsoft\Windows\WaaSMedic`, `\Microsoft\Windows\WindowsUpdate`, and `\Microsoft\WindowsUpdate`.

Undo: Roll back the session in [Time Machine](time-machine.md), or apply another update mode.

Note: Requires administrator rights.

### Security / Recommended

Keeps security updates arriving on a 4-day delay and holds feature updates back for 365 days. Pick this mode for everyday PCs when you want security fixes without Windows Update installing hardware drivers or restarting while you are signed in. It also turns automatic updates, the update services, and the update scheduled tasks back on, so you can apply it right after Disable ALL Updates.

Changes: Under `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate`, sets `ExcludeWUDriversInQualityUpdate = 1`, `DeferFeatureUpdates = 1`, `DeferFeatureUpdatesPeriodInDays = 365`, `DeferQualityUpdates = 1`, and `DeferQualityUpdatesPeriodInDays = 4`, and removes `ProductVersion`, `TargetReleaseVersion`, and `TargetReleaseVersionInfo`. Under `HKLM\SOFTWARE\Microsoft\WindowsUpdate\UX\Settings`, sets `DeferFeatureUpdatesPeriodInDays = 365` and `DeferQualityUpdatesPeriodInDays = 4`. Sets `HKLM\SOFTWARE\Policies\Microsoft\Windows\Device Metadata\PreventDeviceMetadataFromNetwork = 1`, `HKLM\SOFTWARE\Policies\Microsoft\Windows\DriverSearching\DontSearchWindowsUpdate = 1`, and `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU\NoAutoRebootWithLoggedOnUsers = 1`. Removes `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU\NoAutoUpdate`. Sets `wuauserv` to manual start and `UsoSvc` to delayed automatic start. BITS keeps delayed automatic start if Windows already uses it. Otherwise WindowCraft sets BITS to manual start. Enables the scheduled tasks in the six folders listed under Default.

Undo: Roll back the session in [Time Machine](time-machine.md), or apply Default.

Note: Requires administrator rights.

### Stay on this Windows version (security updates)

Pins Windows Update to the Windows 11 version installed at the time you click Apply, using `DisplayVersion` from `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion`. Pick this mode when you want monthly security updates without moving to a newer Windows 11 feature release, without Windows Update installing hardware drivers, and without restarts while you are signed in. It also turns automatic updates, the update services, and the update scheduled tasks back on.

Changes: Under `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate`, sets `ProductVersion = "Windows 11"`, `TargetReleaseVersion = 1`, `TargetReleaseVersionInfo` to the current `DisplayVersion`, and `ExcludeWUDriversInQualityUpdate = 1`, and removes `DeferFeatureUpdates` and `DeferFeatureUpdatesPeriodInDays`. Sets `HKLM\SOFTWARE\Policies\Microsoft\Windows\Device Metadata\PreventDeviceMetadataFromNetwork = 1`, `HKLM\SOFTWARE\Policies\Microsoft\Windows\DriverSearching\DontSearchWindowsUpdate = 1`, and `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU\NoAutoRebootWithLoggedOnUsers = 1`. Removes `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU\NoAutoUpdate`. Sets `wuauserv` to manual start and `UsoSvc` to delayed automatic start. BITS keeps delayed automatic start if Windows already uses it. Otherwise WindowCraft sets BITS to manual start. Enables the scheduled tasks in the six folders listed under Default.

Undo: Roll back the session in [Time Machine](time-machine.md), or apply Default.

Note: Requires administrator rights.

### Disable ALL Updates

Stops Windows Update completely. Use this only when you want to stop all updates and accept the security risk. WindowCraft asks for confirmation first, then turns off automatic updates, stops and disables the update services, disables the update scheduled tasks, and deletes files inside `%SystemRoot%\SoftwareDistribution`.

Changes: Sets `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU\NoAutoUpdate = 1`. Sets `BITS`, `wuauserv`, and `UsoSvc` to `Disabled` and stops them. Disables scheduled tasks in `\Microsoft\Windows\InstallService`, `\Microsoft\Windows\UpdateOrchestrator`, `\Microsoft\Windows\UpdateAssistant`, `\Microsoft\Windows\WaaSMedic`, `\Microsoft\Windows\WindowsUpdate`, and `\Microsoft\WindowsUpdate`. Deletes files inside `%SystemRoot%\SoftwareDistribution`.

Undo: Roll back the session in [Time Machine](time-machine.md) or apply Default to restore the registry policy, services, and scheduled tasks. Deleted files from `%SystemRoot%\SoftwareDistribution` are not restored.

Note: Requires administrator rights. The system stops receiving security fixes. Unattended CLI `--run` refuses this mode.
