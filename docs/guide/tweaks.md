<!-- Made by Nordan -->

# Tweaks & Privacy

Select checkboxes to queue changes, then choose Run Tweaks. A switch, drop-down or action button takes effect when you use it. If you import a profile, its switches and drop-down choices wait for Run Tweaks. Choosing one by hand applies just that item.

WindowCraft asks before you close the window with work still queued. The dialog counts tweaks, apps, AppX packages and optional features across all pages. Press Esc to return. Closing the window discards the remaining selections. Export a profile first if you want to keep them.

If you enter a different administrator account at the Windows elevation prompt, changes to `HKCU` affect that administrator's profile. Use the account you intend to change.

## What the status means

A check mark in the box means you selected the tweak. The status on the right shows what Windows reported at the last scan. For example, `Partial 4/14` means four of the fourteen checks for one tweak matched. Open the eye icon to inspect the individual values. Registry values can match even when a policy or an app ignores them.

Detect Applied replaces the checkbox selection with fully applied tweaks. It also refreshes switches and choices. WindowCraft distinguishes a failed read from an unavailable setting. An unavailable setting stays out of the queue. A green dot means applied, amber means partly applied, gray means unavailable and red means the read failed. Hover over the dot for details, including the number of matching settings. Actions like deleting files have no lasting on or off state.

Clear drops all selected tweaks and imported switches and choices. The other queues stay as they are. Clear leaves Windows settings alone. Open [Time Machine](time-machine.md) to undo recorded changes.

## Presets

A preset replaces the current tweak queue. Each larger preset includes the preceding one. The list below shows the catalog order before WindowCraft checks your Windows build, edition, installed programs, policies and hardware.

| Preset | Total | What it adds |
| --- | --- | --- |
| Minimal | 6 | `restore-point`, `telemetry`, `activity`, `location`, `consumer-features`, `prevent-device-metadata-from-network` |
| Standard | 14 | `delivery-optimization`, `disable-windows-ads`, `disable-search-highlights`, `disable-explorer-auto-discovery`, `wpbt`, `services`, `end-task-on-taskbar`, `delete-temp-files` |
| Advanced | 22 | `widget`, `windows-ai`, `edge-debloat`, `disable-bgapps`, `disable-game-dvr`, `right-click-menu`, `remove-home-and-gallery`, `logi-block` |

When you ask for a restore point, WindowCraft creates it first. If that fails, it stops the run. Review the named actions in the confirmation dialog before you proceed. Time Machine cannot recover files deleted by a cleanup.

## Profiles

Import accepts a WindowCraft profile or a compatible WinUtil JSON file. It replaces the selections across pages. Importing DNS selects the provider. Choose the provider on this page to apply it or use the command line to run the profile. Windows Update modes and custom service rules stay in the export and run through the command line.

WindowCraft reads WinUtil exports saved as a list of IDs, a single ID or an older file with grouped entries. It accepts UTF-8 and Windows PowerShell's UTF-16LE with a byte order mark. Each selection appears once. Both `WPFTweaksDisableLockscreen` and `WPFToggleDisableLockscreen` select Skip the lock screen.

WindowCraft lists unknown or retired selections it skipped. If it skips every entry, your current selections stay in place. The CLI prints skipped IDs to standard error and runs the recognized entries with `--run`.

An unknown top-level field or an unrecognized prefix in a list stops the import. WindowCraft also rejects unknown IDs in its own profiles.

Export writes `%LocalAppData%\WindowCraft\profile.json` and copies a command to the clipboard. The file contains queued items, imported switches and choices still waiting to run, the selected DNS provider and any retained update or service rules. Copy it elsewhere before you export another profile. The command on the clipboard has no `--confirm-item` arguments. Add the confirmations you need before you run it.

Setup and MSI install `windowcraft-cli.exe`. Open PowerShell as administrator in the installation folder. Review the preset before running either example. Supply `--confirm-item ID` for each action that needs approval. Each AppX removal needs its own confirmation. A missing confirmation stops the run before Windows settings change.

```powershell
.\windowcraft-cli.exe --preset standard --run --confirm-item delete-temp-files
.\windowcraft-cli.exe --preset advanced --run --confirm-item delete-temp-files --confirm-item widget
```

The portable download has one executable. Run it from the download folder in an elevated PowerShell window. This example applies the Standard preset on x64. On ARM64, use the ARM64 filename.

```powershell
Start-Process -FilePath .\WindowCraft-2.3.0-x64-portable.exe -ArgumentList '--preset standard --run --confirm-item delete-temp-files' -Wait
```

### Older profiles

WindowCraft skips these retired settings on import and reports the skipped IDs. Existing history stays available for rollback where the recorded change supports it.

- `disable-store-search` blocked access to the Store database.
- `disable-warning-for-unsigned-rdp` suppressed prompts for Remote Desktop files.
- `block-adobe-net` downloaded a hosts list.
- `disable-ipv6` detached IPv6 from network adapters. Use `ipv46` to prefer IPv4.
- `standby-fix` used an obsolete standby policy.
- `s3-sleep` tried to force a firmware sleep state.

## Reading the reference

The following 73 controls use the same IDs as the catalog. For checkboxes the tables show the requested value. For switches they show both directions. A request to remove a value leaves the rest of the key intact. Undo uses the values recorded before the change. The off position of a switch may differ from the state saved in your snapshot.

## Essential

### Stop Windows from sharing activity history

`activity` · Checkbox

Prevents Windows from publishing and uploading user activities. Keeps the current activity feed policy.

The activity feed keeps its existing policy. Windows 11 no longer syncs Timeline history across devices.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\System\PublishUserActivities` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\System\UploadUserActivities` | DWord | `0` |

### Turn off hibernation

`hiber` · Checkbox

Turns off hibernation and removes hiberfil.sys. Fast Startup and hybrid sleep also need this file.

Undo restores the previous hibernation file type and size where Windows supports them.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\FlyoutMenuSettings\ShowHibernateOption` | DWord | `0` |

### Remove Widgets

`widget` · Checkbox

Stops Widgets and WidgetService, removes the Widgets runtime and Windows Web Experience Pack, then restarts File Explorer. Local widget data may be lost. Reinstallation uses Microsoft Store.

This removes `Microsoft.WidgetsPlatformRuntime` and `MicrosoftWindows.Client.WebExperience`. Reinstalling the Web Experience Pack does not restore deleted app data.

### Turn off location access

`location` · Checkbox

Denies location access and disables the Geolocation Service. Windows may stop setting the time zone automatically. [Find my device](https://support.microsoft.com/en-us/windows/find-and-lock-a-lost-windows-device-890bf25e-b8ba-d3fe-8253-e98a12f26316) also needs location access.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location\Value` | String | `Deny` |
| `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Sensor\Overrides\{BFA794E4-F964-4FDB-90F6-51056BFE4B44}\SensorPermissionState` | DWord | `0` |

| Service | Startup | If absent |
| --- | --- | --- |
| `lfsvc` | Disabled | Report error |

### Set background services to manual or disabled

`services` · Checkbox

Sets MapsBroker to manual startup and disables CscService, RemoteRegistry and RetailDemo when present. Disabling CscService stops Offline Files from syncing network folders.

WindowCraft skips optional services that are absent from this installation. If MapsBroker is already disabled, it stays disabled.

| Service | Startup | If absent |
| --- | --- | --- |
| `CscService` | Disabled | Skip |
| `MapsBroker` | Manual | Skip |
| `RemoteRegistry` | Disabled | Skip |
| `RetailDemo` | Disabled | Skip |

### Stop automatic installs of promoted apps

`consumer-features` · Checkbox

Sets the CloudContent policy that stops Windows from installing promoted Microsoft Store apps on its own.

WindowCraft uses this policy on Enterprise, Education and IoT Enterprise editions.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\CloudContent\DisableWindowsConsumerFeatures` | DWord | `1` |

### Limit Windows telemetry

`telemetry` · Checkbox

Reduces data collection. Windows Pro and Home still send required diagnostics. Defender sample submission and error reporting stay unchanged.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo\Enabled` | DWord | `0` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Privacy\TailoredExperiencesWithDiagnosticDataEnabled` | DWord | `0` |
| `HKCU\Software\Microsoft\Speech_OneCore\Settings\OnlineSpeechPrivacy\HasAccepted` | DWord | `0` |
| `HKCU\Software\Microsoft\Input\TIPC\Enabled` | DWord | `0` |
| `HKCU\Software\Microsoft\InputPersonalization\RestrictImplicitInkCollection` | DWord | `1` |
| `HKCU\Software\Microsoft\InputPersonalization\RestrictImplicitTextCollection` | DWord | `1` |
| `HKCU\Software\Microsoft\InputPersonalization\TrainedDataStore\HarvestContacts` | DWord | `0` |
| `HKCU\Software\Microsoft\Personalization\Settings\AcceptedPrivacyPolicy` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection\AllowTelemetry` | DWord | `0` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\Start_TrackProgs` | DWord | `0` |
| `HKCU\Software\Microsoft\Siuf\Rules\NumberOfSIUFInPeriod` | DWord | `0` |
| `HKCU\Software\Microsoft\Siuf\Rules\PeriodInNanoSeconds` | DWord | Remove value |
| `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment\POWERSHELL_TELEMETRY_OPTOUT` | String | `1` |

| Service | Startup | If absent |
| --- | --- | --- |
| `diagtrack` | Disabled | Report error |

### Turn off Delivery Optimization peer sharing

`delivery-optimization` · Checkbox

Sets Delivery Optimization to HTTP only. Downloads can still use a cache on your network.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization\DODownloadMode` | DWord | `0` |

### Turn off BitLocker

`disable-bit-locker` · Checkbox

WindowCraft starts decrypting the system drive in the background. You can keep using the drive while Windows works. The recorded status distinguishes a request to decrypt from a drive that has finished decrypting.

The drive loses BitLocker protection. Time Machine cannot re-encrypt it. To turn encryption back on, open Settings, Privacy & security, Device encryption or use Manage BitLocker.

### Create a restore point

`restore-point` · Checkbox

Creates a restore point on the system drive before any other change. Restores the previous creation interval even on failure.

### Show End task in the taskbar menu

`end-task-on-taskbar` · Checkbox

Adds End task to the taskbar menu of running apps. Ending an app this way can discard unsaved work.

Requires build 22621.2361 or later.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings\TaskbarEndTask` | DWord | `1` |

### Turn off Windows Platform Binary Table execution

`wpbt` · Checkbox

Sets DisableWpbtExecution to 1 so Windows does not run firmware-embedded programs from the ACPI WPBT table during startup.

WindowCraft checks for an ACPI WPBT table before it queues this tweak.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\DisableWpbtExecution` | DWord | `1` |

### Limit device metadata downloads

`prevent-device-metadata-from-network` · Checkbox

Blocks the older Windows device metadata service. Manufacturers can still deliver apps through other channels.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\Device Metadata\PreventDeviceMetadataFromNetwork` | DWord | `1` |

### Run Disk Cleanup

`disk-cleanup` · Checkbox

Deletes files selected by Windows Disk Cleanup on the system drive. Deleted files cannot be restored here.

### Delete temporary files

`delete-temp-files` · Checkbox

Removes unlocked files and folders from `%TEMP%` and `%SystemRoot%\Temp`. It keeps PowerShell compatibility modules in `remoteIpMoProxy_*` folders.

The result lists skipped files and folders. Files that were deleted cannot be restored by Time Machine.

### Turn off folder type discovery in File Explorer

`disable-explorer-auto-discovery` · Checkbox

Sets the general items template for folders without a saved view. Keeps existing folder layouts.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\Bags\AllFolders\Shell\FolderType` | String | `NotSpecified` |

### Turn off Windows tips, ads, and suggestions

`disable-windows-ads` · Checkbox

Limits Windows suggestions in Start, Settings and File Explorer. Some policies require Enterprise or Education.

Two CloudContent policies apply only on Enterprise, Education and IoT Enterprise. A partial result can mean the edition lacks those policies.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\CloudContent\DisableSoftLanding` | DWord | `1` |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\CloudContent\DisableCloudOptimizedContent` | DWord | `1` |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\CloudContent\DisableConsumerAccountStateContent` | DWord | `1` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager\SoftLandingEnabled` | DWord | `0` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager\SubscribedContent-338388Enabled` | DWord | `0` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager\SubscribedContent-338389Enabled` | DWord | `0` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager\SubscribedContent-353698Enabled` | DWord | `0` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager\SystemPaneSuggestionsEnabled` | DWord | `0` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\Start_IrisRecommendations` | DWord | `0` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\ShowSyncProviderNotifications` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\Explorer\NoUseStoreOpenWith` | DWord | `1` |

### Turn off Search Highlights

`disable-search-highlights` · Checkbox

Disables daily illustrations and trending content inside the Windows taskbar search box.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\SearchSettings\IsDynamicSearchBoxEnabled` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\Windows Search\EnableDynamicContentInWSB` | DWord | `0` |

## Advanced

### Group compatible Windows services

`svc-host-splitting` · Checkbox

Sets the svchost.exe grouping threshold to installed RAM. Some services still run separately. Restart Windows to apply. Services in the same process have less isolation.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SYSTEM\CurrentControlSet\Control\SvcHostSplitThresholdInKB` | DWord | Installed RAM in KiB |

### Turn off Brave browser add-ons and reporting

`brave-debloat` · Checkbox

Applies group policies to disable Brave Rewards, Wallet, VPN, AI chat, News, Talk, Tor, and usage reporting in Brave.

WindowCraft checks that Windows has registered `brave.exe`. Restart the browser and open `brave://policy` to see whether it accepted the policies.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SOFTWARE\Policies\BraveSoftware\Brave\BraveRewardsDisabled` | DWord | `1` |
| `HKLM\SOFTWARE\Policies\BraveSoftware\Brave\BraveWalletDisabled` | DWord | `1` |
| `HKLM\SOFTWARE\Policies\BraveSoftware\Brave\BraveVPNDisabled` | DWord | `1` |
| `HKLM\SOFTWARE\Policies\BraveSoftware\Brave\BraveAIChatEnabled` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\BraveSoftware\Brave\BraveStatsPingEnabled` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\BraveSoftware\Brave\BraveNewsDisabled` | DWord | `1` |
| `HKLM\SOFTWARE\Policies\BraveSoftware\Brave\BraveTalkDisabled` | DWord | `1` |
| `HKLM\SOFTWARE\Policies\BraveSoftware\Brave\TorDisabled` | DWord | `1` |
| `HKLM\SOFTWARE\Policies\BraveSoftware\Brave\BraveP3AEnabled` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\BraveSoftware\Brave\UrlKeyedAnonymizedDataCollectionEnabled` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\BraveSoftware\Brave\MetricsReportingEnabled` | DWord | `0` |

### Limit Edge promotions and background activity

`edge-debloat` · Checkbox

Sets Edge policies for recommendations, shopping, diagnostics, the sidebar, Startup Boost and background mode. Some policies depend on the Edge version and device management.

Restart Edge and check `edge://policy`. The browser may reject policies on unmanaged PCs.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SOFTWARE\Policies\Microsoft\EdgeUpdate\CreateDesktopShortcutDefault` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Edge\PersonalizationReportingEnabled` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Edge\ShowRecommendationsEnabled` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Edge\HideFirstRunExperience` | DWord | `1` |
| `HKLM\SOFTWARE\Policies\Microsoft\Edge\UserFeedbackAllowed` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Edge\ConfigureDoNotTrack` | DWord | `1` |
| `HKLM\SOFTWARE\Policies\Microsoft\Edge\AlternateErrorPagesEnabled` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Edge\EdgeShoppingAssistantEnabled` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Edge\MicrosoftEdgeInsiderPromotionEnabled` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Edge\ShowMicrosoftRewards` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Edge\DiagnosticData` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Edge\EdgeAssetDeliveryServiceEnabled` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Edge\DefaultBrowserSettingsCampaignEnabled` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Edge\HubsSidebarEnabled` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Edge\StartupBoostEnabled` | DWord | `0` |
| `HKLM\SOFTWARE\Policies\Microsoft\Edge\BackgroundModeEnabled` | DWord | `0` |

### Remove Microsoft Edge

`remove-edge` · Checkbox

Runs Microsoft Edge setup if Windows allows removal and checks whether the browser is gone. Removal affects all users. If Windows blocks it, you can still turn off Edge background startup.

### Use UTC for the hardware clock

`utc` · Checkbox

Tells Windows to read the hardware clock as UTC. Use this only when all installed systems expect UTC. If the clock contains local time, Windows can show the wrong time after a restart. Check the clock and sync it after signing in.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SYSTEM\CurrentControlSet\Control\TimeZoneInformation\RealTimeIsUniversal` | QWord | `1` |

### Remove OneDrive

`remove-one-drive` · Checkbox

Download any files you need offline before removing OneDrive. Choose [Always keep on this device](https://support.microsoft.com/en-us/onedrive/what-do-the-onedrive-icons-mean) and wait for synchronization to finish. WindowCraft leaves files in place and does not download cloud-only files.

WindowCraft temporarily restricts deletion in the detected OneDrive folder while the uninstaller runs. If Windows has no system copy of `OneDriveSetup.exe`, WindowCraft checks the newest version folder in the current user's OneDrive installation. It copies the installer to a protected folder and checks the Microsoft signature and the original filename in the file metadata before running it. After the uninstaller exits, WindowCraft checks the current user's installation and both Program Files locations. It reports any remaining executable. It removes the standard startup command only if the command has not changed and its executable is gone. Other accounts and the default profile keep their own settings. Reinstalling OneDrive may require signing in again.

### Hide Home and Gallery in File Explorer

`remove-home-and-gallery` · Checkbox

Unpins the Home and Gallery items from the File Explorer navigation pane and sets This PC as the starting view. Restarts Windows Explorer.

WindowCraft skips the Gallery value when the namespace is absent.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKCU\Software\Classes\CLSID\{f874310e-b6b7-47dc-bc84-b9e6b38f5903}\System.IsPinnedToNameSpaceTree` | DWord | `0` |
| `HKCU\Software\Classes\CLSID\{e88865ea-0e1c-4e20-9aa6-edcd0212c87c}\System.IsPinnedToNameSpaceTree` | DWord | `0` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\LaunchTo` | DWord | `1` |

### Set visual effects for performance

`display` · Checkbox

Turns off window and taskbar animations, Aero Peek, window contents while dragging and icon shadows. Sets the menu delay to 200 ms.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKCU\Control Panel\Desktop\DragFullWindows` | String | `0` |
| `HKCU\Control Panel\Desktop\MenuShowDelay` | String | `200` |
| `HKCU\Control Panel\Desktop\WindowMetrics\MinAnimate` | String | `0` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\ListviewAlphaSelect` | DWord | `0` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\ListviewShadow` | DWord | `0` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarAnimations` | DWord | `0` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\VisualEffects\VisualFXSetting` | DWord | `3` |
| `HKCU\Software\Microsoft\Windows\DWM\EnableAeroPeek` | DWord | `0` |

### Turn off reserved storage

`reserved-storage` · Checkbox

Disables the disk space Windows reserves for updates and temporary system files through DISM.

Wait for Windows servicing to finish if DISM reports that the storage is in use.

### Turn off Storage Sense

`storage` · Checkbox

Disables automatic disk cleanup by Storage Sense in the current user profile.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\StorageSense\Parameters\StoragePolicy\01` | DWord | `0` |

### Limit AI tools in Windows apps

`windows-ai` · Checkbox

Restricts supported tools in Paint and Notepad and turns off Click to Do. Use AppX packages to remove Copilot or Microsoft 365 Copilot separately.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI\DisableClickToDo` | DWord | `1` |
| `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Paint\DisableCocreator` | DWord | `1` |
| `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Paint\DisableGenerativeFill` | DWord | `1` |
| `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Paint\DisableImageCreator` | DWord | `1` |
| `HKLM\SOFTWARE\Policies\WindowsNotepad\DisableAIFeatures` | DWord | `1` |

### Turn off Recall snapshots

`disable-recall` · Checkbox

Prevents Recall from saving snapshots on supported computers.

Requires build 26100 or later. A policy can be present even if the PC cannot run Recall.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI\DisableAIDataAnalysis` | DWord | `1` |

### Restrict the Razer installer folder

`razer-block` · Checkbox

Blocks writes to Windows\Installer\Razer only when the folder is empty or missing. Keeps the driver settings for other devices.

### Restrict the Logitech Download Assistant folder

`logi-block` · Checkbox

Blocks writes to Program Files\LogiDownloadAssistant only if the folder is empty or missing. Keeps existing files and running processes.

### Turn off Notification Center and toast popups

`disable-notifications` · Checkbox

Hides Notification Center and turns off notification banners for this account. Sign out and back in if banners still appear.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKCU\Software\Policies\Microsoft\Windows\Explorer\DisableNotificationCenter` | DWord | `1` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\PushNotifications\ToastEnabled` | DWord | `0` |

### Restore the classic right-click menu

`right-click-menu` · Checkbox

WindowCraft sets both registry values below to empty strings and restarts File Explorer to show the full menu. If you applied this tweak in 2.2.4 or earlier and still see the short menu, apply it again.

To restore the menu you had before the first change, open [Time Machine](time-machine.md#roll-back) and roll back the original session. Check the other changes in that session first. To undo just this tweak, use the X-Ray Inspector. WindowCraft restores the saved values and removes only empty keys it created.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKCU\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32\(Default)` | String | Empty string |
| `HKCU\Software\Classes\CLSID\{51668040-5e31-4023-bbe3-149163bd80f1}\InprocServer32\(Default)` | String | Empty string |

### Reset the Windows component base

`reset-component-base` · Checkbox

DISM removes superseded component versions. You will no longer be able to uninstall updates already installed. Windows may need a restart to finish. WindowCraft leaves the restart to you.

### Reset saved folder views

`reset-folder-views` · Checkbox

Deletes the folder layouts and sorting preferences saved by File Explorer. This cannot be undone.

This deletes `Bags` and `BagMRU` under `HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\Shell`. Undo cannot restore these folders. Choose this reset or the folder type setting in a single run. The reset would delete the folder type value.

### Prefer IPv4 over IPv6

`ipv46` · Checkbox

Sets the IPv4 preference flag in DisabledComponents while keeping other IPv6 flags. Restart Windows to apply it.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters\DisabledComponents` | DWord | Set bit `0x20` |

### Turn off Teredo tunneling

`teredo` · Checkbox

Turns off the Teredo interface. Undo restores the previous mode and keeps other IPv6 settings intact.

### Limit background activity for packaged apps

`disable-bgapps` · Checkbox

Changes this account's background app preference. Windows may hide per-app choices. Individual app permissions and desktop programs can still allow background work.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications\GlobalUserDisabled` | DWord | `1` |

### Turn off Game DVR background recording

`disable-game-dvr` · Checkbox

Turns off Game DVR for the current user. Game Bar recording and screenshots may stop working.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKCU\System\GameConfigStore\GameDVR_Enabled` | DWord | `0` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\GameDVR\AppCaptureEnabled` | DWord | `0` |

### Turn off Fast Startup

`disable-fast-startup` · Checkbox

Sets HiberbootEnabled to 0, so Windows shuts the kernel down fully instead of a hybrid boot. Hibernation from the power menu still works.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Power\HiberbootEnabled` | DWord | `0` |

### Turn off Virtualization-Based Security (VBS) and Memory Integrity

`disable-vbs` · Checkbox

Requests that Windows turn off VBS and memory integrity. Firmware locks and managed policies can keep them on. This reduces kernel protection. Restart Windows and check the result.

| Registry value | Type | Requested change |
| --- | --- | --- |
| `HKLM\SYSTEM\CurrentControlSet\Control\DeviceGuard\EnableVirtualizationBasedSecurity` | DWord | `0` |
| `HKLM\SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity\Enabled` | DWord | `0` |

### Run O&O ShutUp10++

`oosubutton` · Action

Downloads OOSU10.exe from O&O and starts it only if Windows trusts the signature and the publisher is O&O Software GmbH.

### DNS server

`changedns` · Provider

Sets DNS for active adapters. Fastest compares Google and Cloudflare. Windows can fall back to unencrypted DNS if DNS over HTTPS fails. DHCP restores automatic DNS.

Fastest runs five queries per protocol for each of the two providers. Each failed query counts as a two-second timeout in the ranking. A failed or cancelled change triggers an attempt to restore the previous server lists and DNS over HTTPS settings on affected adapters. DHCP asks Windows to select servers automatically. Time Machine does not save DNS changes. Record any custom addresses you want to use again later.

| Provider ID | IPv4 | IPv6 |
| --- | --- | --- |
| `Google` | `8.8.8.8`, `8.8.4.4` | `2001:4860:4860::8888`, `2001:4860:4860::8844` |
| `Cloudflare` | `1.1.1.1`, `1.0.0.1` | `2606:4700:4700::1111`, `2606:4700:4700::1001` |
| `Cloudflare_Malware` | `1.1.1.2`, `1.0.0.2` | `2606:4700:4700::1112`, `2606:4700:4700::1002` |
| `Cloudflare_Malware_Adult` | `1.1.1.3`, `1.0.0.3` | `2606:4700:4700::1113`, `2606:4700:4700::1003` |
| `Open_DNS` | `208.67.222.222`, `208.67.220.220` | `2620:119:35::35`, `2620:119:53::53` |
| `Quad9` | `9.9.9.9`, `149.112.112.112` | `2620:fe::fe`, `2620:fe::9` |
| `AdGuard_Ads_Trackers` | `94.140.14.14`, `94.140.15.15` | `2a10:50c0::ad1:ff`, `2a10:50c0::ad2:ff` |
| `AdGuard_Ads_Trackers_Malware_Adult` | `94.140.14.15`, `94.140.15.16` | `2a10:50c0::bad1:ff`, `2a10:50c0::bad2:ff` |

## Preferences

### Detailed stop error screen

`detailed-bso-d` · Switch

Requests four extra stop code parameters. Some versions of the Windows crash screen ignore this setting.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKLM\SYSTEM\CurrentControlSet\Control\CrashControl\DisplayParameters` | DWord | `1` | `0` |

### Battery percentage on the taskbar

`battery-percentage` · Switch

Displays the remaining battery charge as a number next to the battery icon in the system tray.

Requires a battery and build 26100.7019, 26200.7019 or a newer build.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\IsBatteryPercentageEnabled` | DWord | `1` | Remove value |

### Dark theme

`dark-mode` · Switch

Uses dark colors for the Windows shell and supported desktop applications.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme` | DWord | `0` | `1` |
| `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Themes\Personalize\SystemUsesLightTheme` | DWord | `0` | `1` |

### File name extensions in File Explorer

`show-ext` · Switch

Displays file type suffixes like .exe and .txt on all files in File Explorer.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\HideFileExt` | DWord | `0` | `1` |

### Hidden files and folders in File Explorer

`hidden-files` · Switch

Displays files and directories marked with the hidden attribute in File Explorer.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\Hidden` | DWord | `1` | `2` |

### Detailed startup and shutdown status messages

`verbose-logon` · Switch

Shows step-by-step service and policy status messages during sign-in, sign-out, startup, and shutdown.

WindowCraft skips this setting when policy suppresses status messages.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System\VerboseStatus` | DWord | `1` | `0` |

### Show the new Outlook switch

`new-outlook` · Switch

Shows or hides the switch in classic Outlook. Your current mail app stays the same.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Software\Microsoft\Office\16.0\Outlook\Options\General\HideNewOutlookToggle` | DWord | `0` | `1` |

### Always show scrollbars

`scrollbars` · Switch

Keeps scrollbars visible in apps that follow the Windows accessibility setting.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Control Panel\Accessibility\DynamicScrollbars` | DWord | `0` | `1` |

### Multiplane overlay diagnostics

`multiplane-overlay` · Choice

Tests a workaround for display glitches. Results depend on the graphics driver. Undo restores both previous values.

- `Enabled` Uses Windows' default overlay behavior.
- `Disabled (Compatibility)` Sets OverlayTestMode to 5.
- `Fully Disabled` Sets OverlayTestMode to 5 and DisableOverlays to 1.

| Registry value | Type | Enabled | Disabled (Compatibility) | Fully Disabled |
| --- | --- | --- | --- | --- |
| `HKLM\SOFTWARE\Microsoft\Windows\Dwm\OverlayTestMode` | DWord | Remove value | `5` | `5` |
| `HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers\DisableOverlays` | DWord | Remove value | Remove value | `1` |

### Mouse acceleration

`mouse-acceleration` · Switch

Changes pointer acceleration and keeps both mouse speed thresholds.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Control Panel\Mouse\MouseSpeed` | String | `1` or keep `2` | `0` |

### Num Lock at startup

`num-lock` · Switch

Turns on the numeric keypad Num Lock state on the sign-in screen and after signing in.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKU\.Default\Control Panel\Keyboard\InitialKeyboardIndicators` | String | Set bit `0x02` | Clear bit `0x02` |
| `HKCU\Control Panel\Keyboard\InitialKeyboardIndicators` | String | Set bit `0x02` | Clear bit `0x02` |

### Window snapping

`window-snapping` · Switch

Controls whether Windows arranges a window when you drag it to the edge of the screen.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Control Panel\Desktop\WindowArrangementActive` | String | `1` | `0` |

### Home page in Settings

`hide-settings-home` · Switch

Controls whether the Home landing page appears in the Windows Settings app.

Requires build 22621.2361 or later. WindowCraft keeps rules for other pages and skips the change when a machine policy controls page visibility.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\SettingsPageVisibility` | String | Allow Home | Hide Home |

### Bing results in Start on older Windows builds

`bing-search` · Switch

Changes the BingSearchEnabled preference. Newer versions of Windows may ignore it.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Search\BingSearchEnabled` | DWord | `1` | `0` |

### Sign-in screen background blur

`login-blur` · Switch

Applies the acrylic blur effect to the background image on the Windows sign-in screen.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\System\DisableAcrylicBackgroundOnLogon` | DWord | `0` | `1` |

### Skip the lock screen

`disable-lockscreen` · Switch

Requests the sign-in prompt without the lock screen where Windows policy allows it. Sign-in requirements stay the same.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\Personalization\NoLockScreen` | DWord | `1` | Remove value |

### Recommended section in the Start menu

`start-menu-recommendations` · Switch

Sets the policy for the Recommended section in Start and restarts File Explorer. Keeps the lock screen settings.

Requires build 22621 or later and an edition other than Home.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKLM\SOFTWARE\Policies\Microsoft\Windows\Explorer\HideRecommendedSection` | DWord | `0` | `1` |

### Sticky Keys shortcut

`sticky-keys` · Switch

Controls the five-press Shift shortcut and keeps the other Sticky Keys settings.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Control Panel\Accessibility\StickyKeys\Flags` | String | Set bit `0x04` | Clear bit `0x04` |

### Centered taskbar icons

`taskbar-alignment` · Switch

Centers taskbar icons when turned on or moves them to the left edge when turned off.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarAl` | DWord | `1` | `0` |

### Search on the taskbar

`taskbar-search` · Switch

Shows or hides Search. A search box, icon or icon with a label all count as visible.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Search\SearchboxTaskbarMode` | DWord | `1` or keep `2` or `3` | `0` |

### Task View button on the taskbar

`task-view` · Switch

Shows or hides the virtual desktop Task View button on the taskbar.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\ShowTaskViewButton` | DWord | `1` | `0` |

### Game Mode

`game-mode` · Switch

Turns automatic Game Mode on or off in the GameBar registry settings.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Software\Microsoft\GameBar\AllowAutoGameMode` | DWord | `1` | `0` |
| `HKCU\Software\Microsoft\GameBar\AutoGameModeEnabled` | DWord | `1` | `0` |

### Win32 file paths over 260 characters

`long-paths` · Switch

Allows paths longer than 260 characters in applications that support long Win32 paths. Restart open apps after changing this setting.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKLM\SYSTEM\CurrentControlSet\Control\FileSystem\LongPathsEnabled` | DWord | `1` | `0` |

### Seconds in the taskbar clock

`taskbar-clock-seconds` · Switch

Shows seconds in the taskbar clock. This can increase power use.

Requires build 22621.1778 or later.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\ShowSecondsInSystemClock` | DWord | `1` | `0` |

### Taskbar button combining

`taskbar-combine` · Choice

Controls when open windows are grouped into a single taskbar button and restarts File Explorer.

Requires build 22621.2361 or later. WindowCraft also recognizes an explicit zero as Always.

- `Always` Always combines taskbar buttons and hides window titles.
- `When Full` Combines buttons only when the taskbar runs out of space.
- `Never` Shows each open window as its own labeled button.

| Registry value | Type | Always | When Full | Never |
| --- | --- | --- | --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarGlomLevel` | DWord | Remove value | `1` | `2` |

### Title bar window shake

`aero-shake` · Switch

Controls the Windows setting for minimizing other windows when you shake a window by its title bar.

| Registry value | Type | On | Off |
| --- | --- | --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\DisallowShaking` | DWord | `0` | `1` |

### Sudo for Windows

`sudo-mode` · Choice

Configures the native Windows 11 24H2+ sudo command elevation mode.

Requires build 26100 or later and `sudo.exe`. A policy can lock the mode. Before you select a mode, review which process can send input to the elevated command. Unattended activation requires `--confirm-item sudo-mode`.

- `Disabled` Turns off the sudo command.
- `New Window` Runs elevated commands in a separate console window.
- `Input Closed` Runs inline with standard input closed for extra isolation.
- `Inline` Runs elevated commands directly in the current terminal.

| Registry value | Type | Disabled | New Window | Input Closed | Inline |
| --- | --- | --- | --- | --- | --- |
| `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Sudo\Enabled` | DWord | Remove value | `1` | `2` | `3` |

## Performance

### Add the Ultimate Performance power plan

`add-ult-perf` · Action

Activates the WindowCraft copy of Ultimate Performance. Creates it if needed and remembers the previous plan.

### Remove the WindowCraft power plan

`remove-ult-perf` · Action

Removes only the copy created by WindowCraft. If it is active, restores the previous plan first.

WindowCraft checks the power plan identifier and its description. It leaves unrelated plans with the same name alone.

## AppX Packages

Default Removals selects 13 of the 33 packages below. Untick anything you want to keep. WindowCraft keeps Windows Advanced Settings even if an old profile lists Dev Home for removal.

Remove asks for confirmation. WindowCraft tries to remove installed packages for all users and to remove provisioning for new accounts. It reports the two counts separately. Removing an app can delete its local data.

Install uses WinGet with the Microsoft Store source. If an app has no Store ID or the Store rejects the installation, it stays selected and WindowCraft tries the next app. The job reports any failures. The Store can restrict an app by region, account or device. Reinstallation may require you to sign in again.

| App | Package name | Store ID | Default removal |
| --- | --- | --- | --- |
| Feedback Hub | `Microsoft.WindowsFeedbackHub` | `9NBLGGH4R32N` | Yes |
| Get Help | `Microsoft.GetHelp` | `9PKDZBMV1H3T` | Yes |
| Outlook for Windows | `Microsoft.OutlookForWindows` | `9NRX63209R7B` |  |
| Microsoft Teams | `MSTeams` | `XP8BT8DW290MPQ` |  |
| Clipchamp | `Clipchamp.Clipchamp` | `9P1J8S7CCWWT` | Yes |
| Microsoft 365 Copilot | `Microsoft.MicrosoftOfficeHub` | `9WZDNCRD29V9` | Yes |
| Media Player | `Microsoft.ZuneMusic` | `9WZDNCRFJ3PT` |  |
| Bing Search | `Microsoft.BingSearch` | `9NZBF4GT040C` | Yes |
| Quick Assist | `MicrosoftCorporationII.QuickAssist` | `9P7BP5VNWKX5` | Yes |
| Mobile Devices | `MicrosoftWindows.CrossDevice` | `9NTXGKQ8P7N0` |  |
| To Do | `Microsoft.Todos` | `9NBLGGH5R558` | Yes |
| Power Automate | `Microsoft.PowerAutomateDesktop` | `9NFTCH6J7FHV` | Yes |
| Phone Link | `Microsoft.YourPhone` | `9NMPJ99VJBWV` |  |
| Sticky Notes | `Microsoft.MicrosoftStickyNotes` | `9NBLGGH4QGHW` |  |
| Sound Recorder | `Microsoft.WindowsSoundRecorder` | `9WZDNCRFHWKN` |  |
| Clock | `Microsoft.WindowsAlarms` | `9WZDNCRFJ3PR` |  |
| Paint | `Microsoft.Paint` | `9PCFS5B6T72H` |  |
| Notepad | `Microsoft.WindowsNotepad` | `9MSMLRH6LZF3` |  |
| Snipping Tool | `Microsoft.ScreenSketch` | `9MZ95KL8MR0L` |  |
| Copilot | `Microsoft.Copilot` | `9NHT9RB2F4HD` | Yes |
| Calculator | `Microsoft.WindowsCalculator` | `9WZDNCRFHVN5` |  |
| Camera | `Microsoft.WindowsCamera` | `9WZDNCRFJBBG` |  |
| Photos | `Microsoft.Windows.Photos` | `9WZDNCRFJBH4` |  |
| News | `Microsoft.BingNews` | `9WZDNCRFHVFW` | Yes |
| Weather | `Microsoft.BingWeather` | `9WZDNCRFJ3Q2` | Yes |
| Xbox App | `Microsoft.GamingApp` | `9MV0B5HZVK9Z` |  |
| Xbox Game Bar | `Microsoft.XboxGamingOverlay` | `9NZKPSTSNW4P` | Removing Game Bar can cause Windows to ask for an app to open `ms-gamebar`. Turn off Game DVR first if you do not use recording. |
| Xbox Identity Provider | `Microsoft.XboxIdentityProvider` | `9WZDNCRD1HKW` |  |
| Xbox Speech To Text Overlay | `Microsoft.XboxSpeechToTextOverlay` | None |  |
| Xbox TCUI | `Microsoft.Xbox.TCUI` | None |  |
| Start Experiences App | `Microsoft.StartExperiencesApp` | `9PC1H9VN18CM` | Yes |
| Solitaire Collection | `Microsoft.MicrosoftSolitaireCollection` | None | Yes |
| Movies & TV | `Microsoft.ZuneVideo` | `9WZDNCRFJ3P2` |  |

Check sign-in dependencies before removing Xbox Identity Provider or Xbox TCUI. Games and apps outside the Xbox app can use both for Microsoft account sign-in.
