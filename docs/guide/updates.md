<!-- Made by Nordan -->

# Windows Updates

Select a mode and choose Apply as an administrator. WindowCraft records the previous settings in [Time Machine](time-machine.md). Roll back that session if you need the exact previous configuration. Default removes the update policies listed below.

The Active badge is an estimate based on three registry values. WindowCraft checks `NoAutoUpdate = 1` first, then `TargetReleaseVersion = 1`, then the presence of `DeferFeatureUpdatesPeriodInDays`. Otherwise it shows Default. Your organization may enforce other policies.

## What each mode changes

| Mode | Policy entries | Effect |
| --- | ---: | --- |
| Default | 13 | Removes the policy and preference values listed below, restores startup types and enables update tasks where Windows allows it. |
| Security / Recommended | 13 | Requests a 365-day feature update delay and a four-day quality update delay. Excludes drivers and requests that Windows avoid restarting while a user is signed in. |
| Stay on this Windows version (security updates) | 9 | Targets the current Windows 11 release. Keeps driver restrictions and existing quality deferrals. Check that Microsoft still supports the release. |
| Disable ALL Updates | 1 | Requests that Windows stop automatic updates, stops and disables the update services, disables available tasks and clears the update cache. This can prevent security fixes from reaching the PC. |

WindowCraft asks for confirmation before disabling updates. Unattended `--run` refuses that mode. Rolling back restores the recorded settings but cannot bring back deleted files from `%SystemRoot%\SoftwareDistribution`. The result includes a count of skipped files.

The separate [device metadata tweak](tweaks.md) controls `PreventDeviceMetadataFromNetwork`. Changing update modes leaves that policy alone.

## Policy reference

The first eight rows are under `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate`. The `AU` rows use its `AU` subkey. The driver search row is under `HKLM\SOFTWARE\Policies\Microsoft\Windows\DriverSearching`. The last two values are under `HKLM\SOFTWARE\Microsoft\WindowsUpdate\UX\Settings`.

| Value | Default | Security | Stay on this version | Disabled |
| --- | --- | --- | --- | --- |
| `ExcludeWUDriversInQualityUpdate` | Remove | 1 | 1 | Keep |
| `DeferFeatureUpdates` | Remove | 1 | Remove | Keep |
| `DeferFeatureUpdatesPeriodInDays` | Remove | 365 | Remove | Keep |
| `DeferQualityUpdates` | Remove | 1 | Keep | Keep |
| `DeferQualityUpdatesPeriodInDays` | Remove | 4 | Keep | Keep |
| `ProductVersion` | Remove | Remove | Windows 11 | Keep |
| `TargetReleaseVersion` | Remove | Remove | 1 | Keep |
| `TargetReleaseVersionInfo` | Remove | Remove | Current DisplayVersion | Keep |
| `AU\NoAutoUpdate` | Remove | Remove | Remove | 1 |
| `AU\NoAutoRebootWithLoggedOnUsers` | Remove | 1 | 1 | Keep |
| `DontSearchWindowsUpdate` | Remove | 1 | 1 | Keep |
| `UX\Settings\DeferFeatureUpdatesPeriodInDays` | Remove | 365 | Keep | Keep |
| `UX\Settings\DeferQualityUpdatesPeriodInDays` | Remove | 4 | Keep | Keep |

## Services and scheduled tasks

Default, Security and Stay on this version set `wuauserv` to manual and `UsoSvc` to delayed automatic startup. BITS keeps delayed automatic startup when it already uses it. Otherwise WindowCraft sets it to manual. Disable ALL Updates stops all three and sets them to Disabled.

WindowCraft checks the startup types again. If Windows immediately reverses a change, WindowCraft reports the failure and tries to roll back the recorded changes. This also applies if you cancel before cache deletion starts.

WindowCraft checks tasks in these folders. Windows can refuse changes to protected tasks.

- `\Microsoft\Windows\InstallService`
- `\Microsoft\Windows\UpdateOrchestrator`
- `\Microsoft\Windows\UpdateAssistant`
- `\Microsoft\Windows\WaaSMedic`
- `\Microsoft\Windows\WindowsUpdate`
- `\Microsoft\WindowsUpdate`
