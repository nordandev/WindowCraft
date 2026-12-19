<!-- Made by Nordan -->

# Tweaks & Privacy

Tweaks & Privacy lets you change Windows privacy settings, services, visual options, DNS servers, power plans, and preinstalled AppX apps. Controls are grouped across four tabs: Essential, Advanced, Preferences, and AppX Packages.

## Page controls and presets

WindowCraft saves exported profiles and downloaded tools in its data folder, `%LocalAppData%\WindowCraft`.

### Minimal preset

Queues the 6 tweaks in the Minimal preset after clearing your current tweak checkboxes. Pick this preset when you want a small privacy starting point that also creates a restore point.

Included tweaks:

- Create a restore point
- Turn off Windows telemetry
- Turn off activity history
- Turn off location tracking
- Stop automatic installs of promoted apps
- Block device metadata downloads

Undo: Click Clear, or uncheck individual tweaks.

### Standard preset

Replaces your current tweak checkboxes with the 14 tweaks in the Standard preset.

It includes all 6 Minimal tweaks plus 8 more:

- Turn off Delivery Optimization peer sharing
- Turn off Windows tips, ads, and suggestions
- Turn off Search Highlights
- Turn off folder type discovery in File Explorer
- Turn off Windows Platform Binary Table execution
- Set background services to manual or disabled
- Show End task in the taskbar menu
- Delete temporary files

Undo: Click Clear, or uncheck individual tweaks.

### Advanced preset

Selects all 22 tweaks in the Advanced preset and clears any other tweak checkboxes.

It includes all 14 Standard tweaks plus 8 more:

- Remove Widgets
- Remove Windows AI components and policies
- Turn off Microsoft Edge promotions, AI sidebar, and background launch
- Stop packaged apps from running in the background
- Turn off Game DVR background recording
- Restore the classic right-click menu
- Hide Home and Gallery in File Explorer
- Block Logitech Download Assistant

Undo: Click Clear, or uncheck individual tweaks.

### Detect Applied

Scans the live Windows registry and Service Control Manager to check every detectable tweak. It refreshes the live state of all toggles and dropdown choices, then replaces your checkbox selection with every checkbox tweak that is currently fully applied.

Undo: Click Clear to untick the queued tweaks.

### Clear

Unchecks every queued tweak on Essential and Advanced, and drops any pending toggles or dropdown choices loaded by Import.

### Default Removals

Replaces your current selection on the AppX Packages tab and ticks the 13 default preinstalled apps. The list is a starting point; untick what you want to keep before you click Remove.

Included packages:

- Feedback Hub
- Get Help
- Microsoft 365
- Clipchamp
- News
- Weather
- Bing Search
- Start Experiences App
- Solitaire Collection
- Power Automate
- To Do
- Copilot
- Quick Assist

Undo: Untick individual packages.

### Import

Opens a file picker to load a WindowCraft `profile.json` or an earlier WinUtil JSON file. Use it to bring in a saved setup from another run or another PC. Matching apps, tweaks, toggles, dropdown choices, optional features, AppX removals, and the DNS choice are queued right away. If the file sets a Windows Update mode or custom service rules, WindowCraft keeps them for Export or for `windowcraft.exe --config <path> --run` instead of applying them from this page.

Undo: Click Clear to drop the queued tweaks and imported switches and choices. Imported apps, optional features, AppX removals, and the DNS choice stay queued until you change them on their own pages.

### Export

Writes your current selections to `profile.json` in the data folder and copies the `windowcraft.exe --config ... --run` command to the clipboard. Use it to back up your setup or apply the same configuration on another PC. The file includes queued tweaks, apps, optional features, AppX removals, non-default dropdown options, a non-default DNS choice, and any imported toggles, update mode, or service rules.

Changes: `profile.json` in the data folder and clipboard text.

Undo: Delete `profile.json` from the data folder.

### Run Tweaks

Applies every queued checkbox tweak, along with any imported toggles or dropdown choices, inside one [Time Machine](time-machine.md) snapshot session. If any queued tweak cannot be undone automatically, WindowCraft asks for confirmation first.

Changes: Applies each queued item. See the individual entries below for exact keys, services, and commands.

Undo: Roll back the session in Time Machine for reversible items.

### Install

Reinstalls ticked packages from the bottom action bar on the AppX Packages tab. Use it when you want back a built-in app you removed earlier. WindowCraft runs `winget install` for every ticked package that has a Microsoft Store ID. Packages without a Store ID are skipped and stay ticked.

Changes: Installs selected Microsoft Store packages through `winget`.

Undo: Tick the package and click Remove.

### Remove

Uninstalls every ticked package from the bottom action bar on the AppX Packages tab. Each package is removed for all users and deprovisioned so new user accounts do not receive it.

Changes: Removes each ticked AppX package for all users and deprovisions its package family.

Undo: Tick the package and click Install if it has a Microsoft Store ID. Packages without a Store ID cannot be reinstalled from WindowCraft.

## Essential

### Turn off activity history

Stops Windows from recording and uploading your activity history, while leaving the activity feed enabled for clipboard history.

Changes: `HKLM\SOFTWARE\Policies\Microsoft\Windows\System\EnableActivityFeed = 1`, `PublishUserActivities = 0`, `UploadUserActivities = 0`.

Undo: Use Time Machine or X-Ray Inspector. Both remove all three values.

Note: Requires administrator rights.

### Turn off hibernation

Disables hibernation, deletes `hiberfil.sys` to free disk space, and hides Hibernate from the power menu. If you never hibernate your PC, this reclaims the space used by `hiberfil.sys`.

Changes: `HKLM\System\CurrentControlSet\Control\Session Manager\Power\HibernateEnabled = 0`, `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\FlyoutMenuSettings\ShowHibernateOption = 0`, and `powercfg /hibernate off`.

Undo: Use Time Machine or X-Ray Inspector. Both restore both values to `1` and run `powercfg /hibernate on` when firmware supports S4 sleep.

Note: Requires administrator rights.

### Remove Widgets

Uninstalls the Widgets runtime and Windows Web Experience packages for all users, stops running Widget processes, and restarts File Explorer.

Changes: Stops `*Widget*` processes, removes `Microsoft.WidgetsPlatformRuntime` and `MicrosoftWindows.Client.WebExperience` AppX packages for all users, and restarts `explorer.exe`.

Undo: Time Machine and X-Ray Inspector reinstall Windows Web Experience for the current user with `winget install 9MSSGKG348SP`. This leaves the session partly rolled back. It does not restore the Widgets runtime or provision the packages for new accounts.

Note: Requires administrator rights.

### Block Microsoft Store suggestions in Start search

Blocks access to the local Microsoft Store `store.db` file so Start menu searches stop showing suggested Store apps.

Changes: Adds a deny rule for Everyone (`S-1-1-0`, Full access) on `%LOCALAPPDATA%\Packages\Microsoft.WindowsStore_8wekyb3d8bbwe\LocalState\store.db`.

Undo: Use Time Machine or X-Ray Inspector. Both clear the deny rule for `S-1-1-0`.

Note: Blocking access to `store.db` can occasionally cause errors or slow launches in the Microsoft Store app itself.

### Turn off location tracking

Disables system-wide location access, sensor permissions, automatic offline map updates, and the Geolocation service.

Changes: `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location\Value = "Deny"`, `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Sensor\Overrides\{BFA794E4-F964-4FDB-90F6-51056BFE4B44}\SensorPermissionState = 0`, `HKLM\SYSTEM\Maps\AutoUpdateEnabled = 0`, and service `lfsvc` set to Disabled.

Undo: Use Time Machine or X-Ray Inspector. Both restore `"Allow"`, `1`, `1`, and set `lfsvc` to Manual.

Note: Requires administrator rights. Apps and system features that depend on Windows location services stop receiving coordinates.

### Set background services to manual or disabled

Sets `MapsBroker` to Manual start and disables `CscService`, `RemoteRegistry`, and `RetailDemo` without affecting Mobile Hotspot or Store storage. `DiagTrack` is handled by Turn off Windows telemetry instead.

Changes: Services `MapsBroker` (Manual), `CscService` (Disabled, skipped if absent), `RemoteRegistry` (Disabled, skipped if absent), and `RetailDemo` (Disabled, skipped if absent).

Undo: Use Time Machine or X-Ray Inspector. Both restore the prior startup types.

Note: Requires administrator rights. Disabling `CscService` turns off Offline Files.

### Stop automatic installs of promoted apps

Prevents Windows from installing promoted Microsoft Store apps on its own.

Changes: `HKLM\SOFTWARE\Policies\Microsoft\Windows\CloudContent\DisableWindowsConsumerFeatures = 1`.

Undo: Use Time Machine or X-Ray Inspector. Both remove `DisableWindowsConsumerFeatures`.

Note: Requires administrator rights.

### Turn off Windows telemetry

Turns off diagnostic data collection, advertising ID, online speech privacy, typing personalization, and feedback prompts. It also opts out of PowerShell telemetry, stops Windows Defender sample uploads, and disables `diagtrack` and `WerSvc`.

Changes: `HKCU\Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo\Enabled = 0`, `HKCU\Software\Microsoft\Windows\CurrentVersion\Privacy\TailoredExperiencesWithDiagnosticDataEnabled = 0`, `HKCU\Software\Microsoft\Speech_OneCore\Settings\OnlineSpeechPrivacy\HasAccepted = 0`, `HKCU\Software\Microsoft\Input\TIPC\Enabled = 0`, `HKCU\Software\Microsoft\InputPersonalization\RestrictImplicitInkCollection = 1`, `RestrictImplicitTextCollection = 1`, `HKCU\Software\Microsoft\InputPersonalization\TrainedDataStore\HarvestContacts = 0`, `HKCU\Software\Microsoft\Personalization\Settings\AcceptedPrivacyPolicy = 0`, `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\Start_TrackProgs = 0`, `HKCU\Software\Microsoft\Siuf\Rules\NumberOfSIUFInPeriod = 0` (removes `PeriodInNanoSeconds`), `HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection\AllowTelemetry = 0`, `HKLM\SOFTWARE\Policies\Microsoft\Windows\System\PublishUserActivities = 0`, `HKLM\SOFTWARE\Policies\Microsoft\Windows Defender\Spynet\SubmitSamplesConsent = 2`, `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment\POWERSHELL_TELEMETRY_OPTOUT = "1"`, services `diagtrack` (Disabled) and `WerSvc` (Disabled), and an environment-change broadcast to open apps.

Undo: Use Time Machine or X-Ray Inspector. Both restore the prior registry values and service startup types, then broadcast the environment change.

Note: Requires administrator rights.

### Turn off Delivery Optimization peer sharing

Limits Windows Update downloads to Microsoft servers with peer-to-peer sharing turned off.

Changes: `HKLM\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization\DODownloadMode = 0`.

Undo: Use Time Machine or X-Ray Inspector. Both remove `DODownloadMode`.

Note: Requires administrator rights.

### Turn off BitLocker

Starts decrypting the system drive in the background. You can keep using your PC while decryption finishes.

Changes: Starts BitLocker decryption on `%SystemDrive%`.

Undo: Not reversible automatically. Turn encryption back on in Windows Settings under Privacy & security, Device encryption.

Note: Requires administrator rights. Run Tweaks asks for confirmation before running this tweak.

### Create a restore point

Turns on System Protection on the system drive, removes the 1440-minute wait between restore points, and creates `WindowCraft Automatic Restore Point`. Run it before major system changes so you have a Windows restore point to fall back on.

Changes: `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore\SystemRestorePointCreationFrequency = 0`, enables System Protection on `%SystemDrive%`, and creates `WindowCraft Automatic Restore Point`.

Undo: Time Machine restores `SystemRestorePointCreationFrequency` to its previous value, and X-Ray Inspector restores it to the recorded value or `1440`. The created restore point is not deleted automatically.

Note: Requires administrator rights.

### Show End task in the taskbar menu

Adds an End task item to the right-click menu for running apps on the taskbar.

Changes: `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings\TaskbarEndTask = 1`.

Undo: Use Time Machine or X-Ray Inspector. Both remove `TaskbarEndTask`.

### Turn off Windows Platform Binary Table execution

Blocks Windows from running firmware-embedded programs from the ACPI WPBT table during startup.

Changes: `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\DisableWpbtExecution = 1`.

Undo: Use Time Machine or X-Ray Inspector. Both remove `DisableWpbtExecution`.

Note: Requires administrator rights.

### Block device metadata downloads

Stops Windows from downloading device metadata and companion apps over the network when new hardware is connected.

Changes: `HKLM\SOFTWARE\Policies\Microsoft\Windows\Device Metadata\PreventDeviceMetadataFromNetwork = 1`.

Undo: Use Time Machine or X-Ray Inspector. Both remove `PreventDeviceMetadataFromNetwork`.

Note: Requires administrator rights.

### Run Disk Cleanup and component store reset

Runs Disk Cleanup on the system drive and closes its final space report automatically. DISM then removes superseded component versions from the WinSxS store.

Changes: Runs `cleanmgr.exe /d %SystemDrive% /VERYLOWDISK` and `Dism.exe /online /Cleanup-Image /StartComponentCleanup /ResetBase`.

Undo: Not reversible. Deleted files and superseded component backups cannot be restored.

Note: Requires administrator rights. Because `/ResetBase` runs, updates installed so far can no longer be uninstalled.

### Delete temporary files

Empties unlocked files and folders from your user `%TEMP%` folder and `%SystemRoot%\Temp`. It removes junctions and symbolic links themselves without following them into their target folders.

Changes: Empties `%TEMP%` and `%SystemRoot%\Temp`, skipping locked files.

Undo: Not reversible.

Note: Requires administrator rights to clear `%SystemRoot%\Temp`.

### Turn off folder type discovery in File Explorer

Clears saved File Explorer folder views and sets the default folder type to `NotSpecified`. File Explorer then stops scanning folder contents to guess a media template.

Changes: Deletes `HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\Bags` and `HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\BagMRU`, then sets `HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\Bags\AllFolders\Shell\FolderType = "NotSpecified"`.

Undo: Time Machine and X-Ray Inspector remove `FolderType`. Previously deleted `Bags` and `BagMRU` folder views are not restored.

Note: Sign out or restart Windows for the change to take effect.

### Turn off Windows tips, ads, and suggestions

Turns off CloudContent welcome tips, Start menu recommendations, File Explorer OneDrive banners, Settings suggestions, and Microsoft Store prompts in the Open with dialog.

Changes: `HKLM\SOFTWARE\Policies\Microsoft\Windows\CloudContent` (`DisableSoftLanding = 1`, `DisableCloudOptimizedContent = 1`, `DisableConsumerAccountStateContent = 1`), `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager` (`SoftLandingEnabled = 0`, `SubscribedContent-338388Enabled = 0`, `SubscribedContent-338389Enabled = 0`, `SubscribedContent-353698Enabled = 0`, `SystemPaneSuggestionsEnabled = 0`), `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced` (`Start_IrisRecommendations = 0`, `ShowSyncProviderNotifications = 0`), and `HKLM\SOFTWARE\Policies\Microsoft\Windows\Explorer\NoUseStoreOpenWith = 1`.

Undo: Use Time Machine or X-Ray Inspector. Both remove the four `HKLM` policy values and restore the seven `HKCU` values to `1`.

Note: Requires administrator rights for the `HKLM` policy keys.

### Turn off Search Highlights

Turns off daily illustrations and trending content inside the Windows taskbar search box.

Changes: `HKCU\Software\Microsoft\Windows\CurrentVersion\SearchSettings\IsDynamicSearchBoxEnabled = 0` and `HKLM\SOFTWARE\Policies\Microsoft\Windows\Windows Search\EnableDynamicContentInWSB = 0`.

Undo: Use Time Machine or X-Ray Inspector. Both restore `IsDynamicSearchBoxEnabled = 1` and remove `EnableDynamicContentInWSB`.

Note: Requires administrator rights for the `HKLM` policy key.

## Advanced

Every entry on the Advanced tab shows a Caution badge.

### Turn off svchost.exe process splitting

Raises the `svchost.exe` split threshold to your total installed physical memory in KB so Windows groups services into fewer `svchost.exe` processes.

Changes: `HKLM\SYSTEM\CurrentControlSet\Control\SvcHostSplitThresholdInKB = {ram_kb}`.

Undo: Use Time Machine or X-Ray Inspector. Both restore the prior value, or `3670016` if no snapshot exists.

Note: Requires administrator rights and a Windows restart. On PCs with 16 GB RAM or more, memory savings are minimal and service isolation is reduced.

### Turn off Brave browser add-ons and reporting

Applies Group Policy settings in Brave to disable Brave Rewards, Wallet, VPN, AI chat, News, Talk, and Tor. The same policies stop stats pings, P3A, anonymized URL collection, Safe Browsing extended reporting, and metrics reporting.

Changes: Writes 12 `DWord` values under `HKLM\SOFTWARE\Policies\BraveSoftware\Brave`: `BraveRewardsDisabled = 1`, `BraveWalletDisabled = 1`, `BraveVPNDisabled = 1`, `BraveAIChatEnabled = 0`, `BraveStatsPingEnabled = 0`, `BraveNewsDisabled = 1`, `BraveTalkDisabled = 1`, `TorDisabled = 1`, `BraveP3AEnabled = 0`, `UrlKeyedAnonymizedDataCollectionEnabled = 0`, `SafeBrowsingExtendedReportingEnabled = 0`, `MetricsReportingEnabled = 0`.

Undo: Use Time Machine or X-Ray Inspector. Both remove all 12 values.

Note: Requires administrator rights.

### Suppress warnings for unsigned RDP files

Hides security prompts when you open unsigned `.rdp` Remote Desktop connection files. Use it if you open your own unsigned `.rdp` files and do not want to confirm each launch.

Changes: `HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Terminal Services\Client\RedirectionWarningDialogVersion = 1` and `HKCU\SOFTWARE\Microsoft\Terminal Server Client\RdpLaunchConsentAccepted = 1`.

Undo: Use Time Machine or X-Ray Inspector. Both remove both values.

Note: Requires administrator rights for the `HKLM` policy key.

### Turn off Microsoft Edge promotions, AI sidebar, and background launch

Applies Group Policy settings in Microsoft Edge to disable desktop shortcuts, diagnostic data, personalization reporting, recommendations, first-run screens, feedback, Collections, Shopping Assistant, Insider promotions, Microsoft Rewards, Web Widget, Asset Delivery, Wallet donations, default browser prompts, Copilot sidebar, Startup Boost, and background mode. It also blocks one extension ID and enables Do Not Track.

Changes: Writes `HKLM\SOFTWARE\Policies\Microsoft\EdgeUpdate\CreateDesktopShortcutDefault = 0`, `HKLM\SOFTWARE\Policies\Microsoft\Edge\ExtensionInstallBlocklist\1 = "ofefcgjbeghpigppfmkologfjadafddi"`, and 19 `DWord` values under `HKLM\SOFTWARE\Policies\Microsoft\Edge`: `PersonalizationReportingEnabled = 0`, `ShowRecommendationsEnabled = 0`, `HideFirstRunExperience = 1`, `UserFeedbackAllowed = 0`, `ConfigureDoNotTrack = 1`, `AlternateErrorPagesEnabled = 0`, `EdgeCollectionsEnabled = 0`, `EdgeShoppingAssistantEnabled = 0`, `MicrosoftEdgeInsiderPromotionEnabled = 0`, `ShowMicrosoftRewards = 0`, `WebWidgetAllowed = 0`, `DiagnosticData = 0`, `EdgeAssetDeliveryServiceEnabled = 0`, `WalletDonationEnabled = 0`, `DefaultBrowserSettingsCampaignEnabled = 0`, `HubsSidebarEnabled = 0`, `StartupBoostEnabled = 0`, `BackgroundModeEnabled = 0`, `CopilotCDPPageContext = 0`.

Undo: Use Time Machine or X-Ray Inspector. Both remove all 21 values.

Note: Requires administrator rights.

### Remove Microsoft Edge

Asks the Edge installer to remove the browser for all users and delete its profile data (bookmarks, history, and saved passwords) for good. Queue this only if you already have another browser and do not need anything saved in Edge. WindowCraft reports an error if the browser executable remains after setup exits.

Changes: Runs Edge `setup.exe --uninstall --system-level --force-uninstall --delete-profile`. WindowCraft creates a temporary marker at `%SystemRoot%\SystemApps\Microsoft.MicrosoftEdge_8wekyb3d8bbwe\MicrosoftEdge.exe` if the file is absent. It removes its own marker when setup exits.

Undo: Rolling back the session in Time Machine runs `winget install Microsoft.Edge` and leaves the session partly rolled back. That brings back the browser only; deleted profile data cannot be restored. X-Ray Inspector shows no undo button for this tweak.

Note: Requires administrator rights. Run Tweaks asks for confirmation before running this tweak. Microsoft patched `--force-uninstall` on recent Windows 11 builds outside the EEA; if Edge stays installed, use the Edge policy tweak to disable its background launch instead.

### Use UTC for the hardware clock

Tells Windows to treat the motherboard real-time clock as Coordinated Universal Time (UTC) instead of local time. If you dual-boot Linux or macOS, this stops the clock from jumping between operating systems.

Changes: `HKLM\SYSTEM\CurrentControlSet\Control\TimeZoneInformation\RealTimeIsUniversal = 1` (`QWord`).

Undo: Use Time Machine or X-Ray Inspector. Both restore `0`.

Note: Requires administrator rights.

### Remove OneDrive

Uninstalls OneDrive, disables `OneSyncSvc`, cleans up leftover OneDrive app folders, and restarts File Explorer. While `OneDriveSetup.exe /uninstall` runs, WindowCraft puts a temporary deny-delete rule on your `OneDrive` folder to protect your files, then deletes that folder only if it is empty.

Changes: Service `OneSyncSvc` (Disabled, skipped if absent), runs `OneDriveSetup.exe /uninstall`, stops `FileCoAuth` and `explorer`, deletes `%LOCALAPPDATA%\Microsoft\OneDrive` and `%ProgramData%\Microsoft OneDrive`, removes `HKCU\Environment\OneDrive` if your `OneDrive` folder was empty, and restarts `explorer.exe`.

Undo: Time Machine and X-Ray Inspector restore `OneSyncSvc` startup and the user's original OneDrive sign-in command, then run `winget install Microsoft.OneDrive`.

Note: Requires administrator rights.

### Hide Home and Gallery in File Explorer

Unpins Home and Gallery from the File Explorer navigation pane and sets File Explorer to open directly to This PC.

Changes: `HKCU\Software\Classes\CLSID\{f874310e-b6b7-47dc-bc84-b9e6b38f5903}\System.IsPinnedToNameSpaceTree = 0`, `HKCU\Software\Classes\CLSID\{e88865ea-0e1c-4e20-9aa6-edcd0212c87c}\System.IsPinnedToNameSpaceTree = 0`, and `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\LaunchTo = 1`.

Undo: Use Time Machine or X-Ray Inspector. Both remove all three values.

### Set visual effects for performance

Turns off window animations, full-window dragging, list-view shadows and alpha selection, taskbar animations, Aero Peek, and the taskbar Chat icon. It also shortens the menu show delay from 400 ms to 200 ms and sets keyboard delay to 0.

Changes: `HKCU\Control Panel\Desktop` (`DragFullWindows = "0"`, `MenuShowDelay = "200"`, `UserPreferencesMask = 9012038010000000`), `HKCU\Control Panel\Desktop\WindowMetrics\MinAnimate = "0"`, `HKCU\Control Panel\Keyboard\KeyboardDelay = "0"`, `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced` (`ListviewAlphaSelect = 0`, `ListviewShadow = 0`, `TaskbarAnimations = 0`, `TaskbarMn = 0`), `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\VisualEffects\VisualFXSetting = 3`, and `HKCU\Software\Microsoft\Windows\DWM\EnableAeroPeek = 0`.

Undo: Use Time Machine or X-Ray Inspector. Both restore the prior values and remove `UserPreferencesMask`.

### Turn off reserved storage

Releases the disk space Windows reserves for updates and servicing through DISM.

Changes: Disables Windows reserved storage through DISM.

Undo: Use Time Machine or X-Ray Inspector. Both re-enable Windows reserved storage through DISM.

Note: Requires administrator rights.

### Turn off Storage Sense

Stops Storage Sense from cleaning up disk space automatically for your account.

Changes: `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\StorageSense\Parameters\StoragePolicy\01 = 0`.

Undo: Use Time Machine or X-Ray Inspector. Both restore `1`.

### Remove Windows AI components and policies

Turns off Recall snapshots, Click to Do, Paint AI, Copilot and Notepad AI through policy settings. WindowCraft also disables `WSAIFabricSvc` and Recall and asks Windows to remove the AI packages.

Some builds of Windows protect `MicrosoftWindows.Client.CoreAI` from removal. If it stays installed, WindowCraft reports which package remains. The policy and service changes still take effect.

Changes: Under `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI`, sets `DisableAIDataAnalysis = 1`, `DisableClickToDo = 1`, `DisableCocreator = 1`, `DisableGenerativeFill = 1`, and `DisableImageCreator = 1`. Sets `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsCopilot\TurnOffWindowsCopilot = 1` and `HKLM\SOFTWARE\Policies\WindowsNotepad\DisableAIFeatures = 1`. Sets service `WSAIFabricSvc` to Disabled (skipped if absent), adds an entry for `MicrosoftWindows.Client.CoreAI` under `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Appx\AppxAllUserStore\EndOfLife`, requests removal of `*Copilot*`, `Microsoft.MicrosoftOfficeHub` and `MicrosoftWindows.Client.CoreAI` for all users, and disables the `Recall` optional feature.

Undo: Not reversible automatically. Rolling back the session in Time Machine removes the 7 policy values and restores `WSAIFabricSvc`, then leaves the session partly rolled back. It does not restore removed packages, the `EndOfLife` key, or `Recall`. X-Ray Inspector shows no undo button for this tweak.

Note: Requires administrator rights. Run Tweaks asks for confirmation before running this tweak.

### Block automatic Razer software installation

Stops Windows from installing Razer software automatically when you connect Razer hardware. It disables automatic Windows Update driver searches and device co-installers, empties `%SystemRoot%\Installer\Razer`, and blocks writes to that folder.

Changes: `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\DriverSearching\SearchOrderConfig = 0`, `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Device Installer\DisableCoInstallers = 1`, empties `%SystemRoot%\Installer\Razer`, and denies Write permission for Everyone (`S-1-1-0`) on that folder.

Undo: Time Machine and X-Ray Inspector restore the two registry values and remove the deny rule. WindowCraft removes the folder only if it created it and the folder is still empty.

Note: Requires administrator rights. Deleted files inside `%SystemRoot%\Installer\Razer` are not restored. Turning off `SearchOrderConfig` and `DisableCoInstallers` disables automatic Windows driver searching and device co-installers for all newly connected hardware, including non-Razer devices.

### Block Logitech Download Assistant

Ends `logi_download_assistant`, empties its folder, and blocks writes to that folder.

Changes: Stops `logi_download_assistant`, empties `%ProgramW6432%\LogiDownloadAssistant`, and denies Write permission for Everyone (`S-1-1-0`) on that folder.

Undo: Time Machine and X-Ray Inspector remove the deny rule. WindowCraft removes the folder only if it created it and the folder is still empty.

Note: Requires administrator rights. Deleted files inside `%ProgramW6432%\LogiDownloadAssistant` are not restored.

### Turn off Notification Center and toast popups

Disables the taskbar Notification Center flyout and desktop toast notifications for your account.

Changes: `HKCU\Software\Policies\Microsoft\Windows\Explorer\DisableNotificationCenter = 1` and `HKCU\Software\Microsoft\Windows\CurrentVersion\PushNotifications\ToastEnabled = 0`.

Undo: Use Time Machine or X-Ray Inspector. Both remove `DisableNotificationCenter` and restore `ToastEnabled = 1`.

### Block Adobe activation and tracking hosts

Downloads a commit-pinned, SHA-256-verified Adobe blocklist from GitHub, adds it to the system `hosts` file inside a fenced `ADOBE` section, and flushes the DNS cache. The list holds Adobe activation and tracking domains.

Changes: Adds a fenced `ADOBE` section to `%SystemRoot%\System32\drivers\etc\hosts` and flushes the DNS resolver cache.

Undo: Use Time Machine or X-Ray Inspector. Both remove the `ADOBE` section from `hosts` and flush the DNS cache.

Note: Requires administrator rights and internet access when applying.

### Restore the classic right-click menu

Brings back the full classic right-click menu in File Explorer and on the desktop, then restarts File Explorer.

Changes: Sets the default value of `HKCU\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32` to `""` and restarts `explorer.exe`.

Undo: Use Time Machine or X-Ray Inspector. Both delete the `{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}` key tree and restart `explorer.exe`.

### Prefer IPv4 over IPv6

Tells Windows to prefer IPv4 connections over IPv6 while keeping IPv6 enabled. You can queue only one of Prefer IPv4 over IPv6, Turn off Teredo tunneling, and Turn off IPv6 at a time.

Changes: `HKLM\SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters\DisabledComponents = 32` (`0x20`).

Undo: Use Time Machine or X-Ray Inspector. Both restore `0`.

Note: Requires administrator rights.

### Turn off Teredo tunneling

Disables the Teredo IPv6 transition interface. You can queue only one of Prefer IPv4 over IPv6, Turn off Teredo tunneling, and Turn off IPv6 at a time.

Changes: `HKLM\SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters\DisabledComponents = 1` and `netsh interface teredo set state disabled`.

Undo: Use Time Machine or X-Ray Inspector. Both restore `0` and run `netsh interface teredo set state default`.

Note: Requires administrator rights.

### Turn off IPv6

Turns off IPv6 across Windows and unbinds `ms_tcpip6` from all network adapters. You can queue only one of Prefer IPv4 over IPv6, Turn off Teredo tunneling, and Turn off IPv6 at a time.

Changes: `HKLM\SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters\DisabledComponents = 255` (`0xFF`) and unbinds `ms_tcpip6` from network adapters.

Undo: Use Time Machine or X-Ray Inspector. Both restore `0` and re-enable `ms_tcpip6`.

Note: Requires administrator rights and a Windows restart. Fully disabling IPv6 is not recommended by Microsoft and can break Microsoft Store, WSL, or Hyper-V; use Prefer IPv4 over IPv6 instead.

### Stop packaged apps from running in the background

Blocks Microsoft Store and UWP apps from running background tasks for your account.

Changes: `HKCU\Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications\GlobalUserDisabled = 1`.

Undo: Use Time Machine or X-Ray Inspector. Both restore `0`.

### Turn off Game DVR background recording

Disables Windows Game DVR background clip capture through group policy and user settings to reduce gaming overhead.

Changes: `HKLM\SOFTWARE\Policies\Microsoft\Windows\GameDVR\AllowGameDVR = 0`, `HKCU\System\GameConfigStore\GameDVR_Enabled = 0`, and `HKCU\Software\Microsoft\Windows\CurrentVersion\GameDVR\AppCaptureEnabled = 0`.

Undo: Use Time Machine or X-Ray Inspector. Both remove `AllowGameDVR` and restore `GameDVR_Enabled = 1` and `AppCaptureEnabled = 1`.

Note: Requires administrator rights for the `HKLM` policy key.

### Turn off Fast Startup

Sets `HiberbootEnabled` to `0` so Windows performs a full kernel shutdown instead of a hybrid boot, while keeping manual hibernation from the power menu available.

Changes: `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Power\HiberbootEnabled = 0`.

Undo: Use Time Machine or X-Ray Inspector. Both restore `1`.

Note: Requires administrator rights.

### Turn off Virtualization-Based Security (VBS) and Memory Integrity

Disables Virtualization-Based Security (VBS) and Hypervisor-Protected Code Integrity (HVCI) through DeviceGuard registry settings.

Changes: `HKLM\SYSTEM\CurrentControlSet\Control\DeviceGuard\EnableVirtualizationBasedSecurity = 0` and `HKLM\SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity\Enabled = 0`.

Undo: Use Time Machine or X-Ray Inspector. Both restore both values to `1`.

Note: Requires administrator rights and a Windows restart. Reduces kernel exploit protection in exchange for lower gaming overhead.

### Run O&O ShutUp10++

Downloads `OOSU10.exe` from `https://dl5.oo-software.com/files/ooshutup10/OOSU10.exe` into the data folder, verifies its Authenticode signature, and launches it. Click Run when you want to use O&O ShutUp10++ alongside WindowCraft.

Changes: Saves `OOSU10.exe` in the data folder, plus any settings you change inside O&O ShutUp10++.

Undo: Revert settings inside `OOSU10.exe`. Changes made inside O&O ShutUp10++ are not tracked by Time Machine.

### DNS server

Sets IPv4, IPv6, and DNS-over-HTTPS servers (with automatic fallback to UDP) on all connected network adapters, then flushes the DNS cache. Use it to switch to a different DNS provider, pick the fastest resolver automatically, or return adapters to DHCP.

Options in the dropdown:

- Default or DHCP: clears static DNS servers on connected adapters so they use DHCP-assigned DNS.
- Fastest: benchmarks Google and Cloudflare for 5 rounds over UDP, TCP, and DoH, then applies the fastest responding provider.
- Google: IPv4 `8.8.8.8`, `8.8.4.4`; IPv6 `2001:4860:4860::8888`, `2001:4860:4860::8844`; DoH `https://dns.google/dns-query`.
- Cloudflare: IPv4 `1.1.1.1`, `1.0.0.1`; IPv6 `2606:4700:4700::1111`, `2606:4700:4700::1001`; DoH `https://cloudflare-dns.com/dns-query`.
- Cloudflare_Malware: IPv4 `1.1.1.2`, `1.0.0.2`; IPv6 `2606:4700:4700::1112`, `2606:4700:4700::1002`; DoH `https://security.cloudflare-dns.com/dns-query`.
- Cloudflare_Malware_Adult: IPv4 `1.1.1.3`, `1.0.0.3`; IPv6 `2606:4700:4700::1113`, `2606:4700:4700::1003`; DoH `https://family.cloudflare-dns.com/dns-query`.
- Open_DNS: IPv4 `208.67.222.222`, `208.67.220.220`; IPv6 `2620:119:35::35`, `2620:119:53::53`; DoH `https://doh.opendns.com/dns-query`.
- Quad9: IPv4 `9.9.9.9`, `149.112.112.112`; IPv6 `2620:fe::fe`, `2620:fe::9`; DoH `https://dns.quad9.net/dns-query`.
- AdGuard_Ads_Trackers: IPv4 `94.140.14.14`, `94.140.15.15`; IPv6 `2a10:50c0::ad1:ff`, `2a10:50c0::ad2:ff`; DoH `https://dns.adguard-dns.com/dns-query`.
- AdGuard_Ads_Trackers_Malware_Adult: IPv4 `94.140.14.15`, `94.140.15.16`; IPv6 `2a10:50c0::bad1:ff`, `2a10:50c0::bad2:ff`; DoH `https://family.adguard-dns.com/dns-query`.

Changes: Updates IPv4, IPv6, and DoH DNS settings on connected network adapters and flushes the DNS resolver cache.

Undo: Select Default or DHCP in the dropdown. DNS changes are not recorded in Time Machine snapshots.

Note: Requires administrator rights.

## Preferences

Every control on the Preferences tab applies as soon as you switch or select it, and creates a [Time Machine](time-machine.md) snapshot.

### Detailed stop error screen

Shows the four hexadecimal stop code parameters on the Windows crash screen.

Changes: `HKLM\SYSTEM\CurrentControlSet\Control\CrashControl\DisplayParameters = 1` (off: `0`).

Undo: Turn off the switch, or use Time Machine or X-Ray Inspector.

Note: Requires administrator rights.

### Battery percentage on the taskbar

Displays the remaining battery charge percentage next to the system tray battery icon.

Changes: `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\IsBatteryPercentageEnabled = 1` (off: removed).

Undo: Turn off the switch, or use Time Machine or X-Ray Inspector.

### Dark theme

Switches Windows apps and shell surfaces between dark and light themes, then refreshes the shell theme.

Changes: `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme = 0` (off: `1`), `SystemUsesLightTheme = 0` (off: `1`), and refreshes the shell theme.

Undo: Turn off the switch, or use Time Machine or X-Ray Inspector.

### File name extensions in File Explorer

Shows file suffixes (`.exe`, `.txt`, and others) on every file in File Explorer, then restarts File Explorer.

Changes: `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\HideFileExt = 0` (off: `1`) and restarts `explorer.exe`.

Undo: Turn off the switch, or use Time Machine or X-Ray Inspector.

### Hidden files and folders in File Explorer

Reveals files and folders that have the hidden attribute in File Explorer, then restarts File Explorer.

Changes: `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\Hidden = 1` (off: `2`) and restarts `explorer.exe`.

Undo: Turn off the switch, or use Time Machine or X-Ray Inspector.

### Detailed startup and shutdown status messages

Prints verbose service and policy progress messages during startup, sign-in, sign-out, and shutdown.

Changes: `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System\VerboseStatus = 1` (off: `0`).

Undo: Turn off the switch, or use Time Machine or X-Ray Inspector.

Note: Requires administrator rights.

### New Outlook for Windows

Controls whether Office 16 uses the new Outlook app and whether the switch toggle appears inside classic Outlook. Turn it off if you want to stay on classic Outlook and stop the automatic move to the new Outlook.

Changes: `HKCU\SOFTWARE\Microsoft\Office\16.0\Outlook\Preferences\UseNewOutlook = 1` (off: `0`), `HKCU\Software\Microsoft\Office\16.0\Outlook\Options\General\HideNewOutlookToggle = 0` (off: `1`), `HKCU\Software\Policies\Microsoft\Office\16.0\Outlook\Options\General\DoNewOutlookAutoMigration` removed when on (off: `0`, which stops the automatic move to the new Outlook), and `HKCU\Software\Policies\Microsoft\Office\16.0\Outlook\Preferences\NewOutlookMigrationUserSetting = 0` (off: removed).

Undo: Toggle the switch, or use Time Machine or X-Ray Inspector.

### Always show scrollbars

Keeps UWP and XAML scrollbars at full width instead of auto-collapsing when the pointer moves away.

Changes: `HKCU\Control Panel\Accessibility\DynamicScrollbars = 0` (off: `1`).

Undo: Turn off the switch, or use Time Machine or X-Ray Inspector.

### Multiplane overlay

Sets how Desktop Window Manager handles Multiplane Overlay (MPO) using a three-option selector. Choose Disabled (Compatibility) for the less aggressive method, Fully Disabled for the more aggressive method, or Enabled for Windows' default behavior.

Options:

- Enabled: removes `OverlayTestMode` and `DisableOverlays` to use Windows' default behavior.
- Disabled (Compatibility): sets `OverlayTestMode = 5` and removes `DisableOverlays`.
- Fully Disabled: sets `OverlayTestMode = 5` and `DisableOverlays = 1`.

Changes: `HKLM\SOFTWARE\Microsoft\Windows\Dwm\OverlayTestMode` and `HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers\DisableOverlays`.

Undo: Select Enabled, or use Time Machine or X-Ray Inspector.

Note: Requires administrator rights.

### Mouse acceleration

Controls pointer acceleration speed and movement thresholds.

Changes: `HKCU\Control Panel\Mouse\MouseSpeed = "1"` (off: `"0"`), `MouseThreshold1 = "6"` (off: `"0"`), and `MouseThreshold2 = "10"` (off: `"0"`).

Undo: Toggle the switch, or use Time Machine or X-Ray Inspector.

### Num Lock at startup

Turns Num Lock on automatically on the sign-in screen and after signing in.

Changes: `HKU\.Default\Control Panel\Keyboard\InitialKeyboardIndicators = "2"` (off: `"0"`) and `HKCU\Control Panel\Keyboard\InitialKeyboardIndicators = "2"` (off: `"0"`).

Undo: Turn off the switch, or use Time Machine or X-Ray Inspector.

Note: Requires administrator rights for `HKU\.Default`.

### Window snapping

Controls Snap Windows drag-to-edge and corner tiling.

Changes: `HKCU\Control Panel\Desktop\WindowArrangementActive = "1"` (off: `"0"`).

Undo: Toggle the switch, or use Time Machine or X-Ray Inspector.

### Network connectivity during Modern Standby

Controls whether network adapters stay connected on AC and battery power while the PC is in S0 Modern Standby.

Changes: `HKLM\SOFTWARE\Policies\Microsoft\Power\PowerSettings\f15576e8-98b7-4186-b944-eafa664402d9\ACSettingIndex = 1` (off: `0`) and `DCSettingIndex = 1` (off: `0`).

Undo: Toggle the switch, or use Time Machine or X-Ray Inspector.

Note: Requires administrator rights.

### Traditional S3 sleep mode

Disables S0 Modern Standby and requests traditional S3 suspend-to-RAM sleep. Turn it on when your hardware supports S3 and you want S3 sleep instead of Modern Standby.

Changes: `HKLM\SYSTEM\CurrentControlSet\Control\Power\PlatformAoAcOverride = 0` (off: removed).

Undo: Turn off the switch, or use Time Machine or X-Ray Inspector.

Note: Requires administrator rights and hardware or BIOS support for S3 sleep.

### Home page in Settings

Shows or hides the Home landing page in Windows Settings.

Changes: `HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\SettingsPageVisibility = "show:home"` (off: `"hide:home"`).

Undo: Toggle the switch, or use Time Machine or X-Ray Inspector.

### Bing web results in Start menu search

Includes or removes Bing web results when you search from the Start menu or taskbar, then restarts File Explorer.

Changes: `HKCU\Software\Microsoft\Windows\CurrentVersion\Search\BingSearchEnabled = 1` (off: `0`), removes `HKCU\Software\Policies\Microsoft\Windows\Explorer\DisableSearchBoxSuggestions` when on (off: `1`), and restarts `explorer.exe`.

Undo: Toggle the switch, or use Time Machine or X-Ray Inspector.

### Sign-in screen background blur

Turns the acrylic blur effect behind the sign-in screen background on or off.

Changes: `HKLM\SOFTWARE\Policies\Microsoft\Windows\System\DisableAcrylicBackgroundOnLogon = 0` (off: `1`).

Undo: Toggle the switch, or use Time Machine or X-Ray Inspector.

Note: Requires administrator rights.

### Skip the lock screen

Hides the Windows lock screen so startup and wake go straight to the sign-in prompt.

Changes: `HKLM\SOFTWARE\Policies\Microsoft\Windows\Personalization\NoLockScreen = 1` (off: removed).

Undo: Turn off the switch, or use Time Machine or X-Ray Inspector.

Note: Requires administrator rights.

### Recommended section in the Start menu

Shows or hides the Recommended section in the Start menu, then restarts File Explorer.

Changes: `HKLM\SOFTWARE\Microsoft\PolicyManager\current\device\Start\HideRecommendedSection = 0` (off: `1`), `HKLM\SOFTWARE\Microsoft\PolicyManager\current\device\Education\IsEducationEnvironment = 0` (off: `1`), `HKLM\SOFTWARE\Policies\Microsoft\Windows\Explorer\HideRecommendedSection = 0` (off: `1`), and restarts `explorer.exe`.

Undo: Toggle the switch, or use Time Machine or X-Ray Inspector.

Note: Requires administrator rights. Turning this off also disables lock screen Windows Spotlight.

### Sticky Keys shortcut

Controls whether pressing Shift five times opens the Sticky Keys accessibility prompt.

Changes: `HKCU\Control Panel\Accessibility\StickyKeys\Flags = "506"` (off: `"58"`, `String`).

Undo: Toggle the switch, or use Time Machine or X-Ray Inspector.

### Centered taskbar icons

Places taskbar icons in the center when on, or aligns them to the left edge when off, then restarts File Explorer.

Changes: `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarAl = 1` (off: `0`) and restarts `explorer.exe`.

Undo: Toggle the switch, or use Time Machine or X-Ray Inspector.

### Search button on the taskbar

Shows or hides the search icon on the Windows taskbar.

Changes: `HKCU\Software\Microsoft\Windows\CurrentVersion\Search\SearchboxTaskbarMode = 1` (off: `0`).

Undo: Toggle the switch, or use Time Machine or X-Ray Inspector.

### Task View button on the taskbar

Controls whether the Task View virtual desktop button appears on the taskbar.

Changes: `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\ShowTaskViewButton = 1` (off: `0`).

Undo: Toggle the switch, or use Time Machine or X-Ray Inspector.

### Game Mode

Turns Windows Game Mode on or off for your account.

Changes: `HKCU\Software\Microsoft\GameBar\AllowAutoGameMode = 1` (off: `0`) and `AutoGameModeEnabled = 1` (off: `0`).

Undo: Toggle the switch, or use Time Machine or X-Ray Inspector.

### Win32 file paths over 260 characters

Lifts the 260-character `MAX_PATH` limit for Win32 apps that declare long-path support. Turn it on if you use Win32 apps that need paths longer than 260 characters.

Changes: `HKLM\SYSTEM\CurrentControlSet\Control\FileSystem\LongPathsEnabled = 1` (off: `0`).

Undo: Turn off the switch, or use Time Machine or X-Ray Inspector.

Note: Requires administrator rights.

### Seconds in the taskbar clock

Shows seconds next to hours and minutes in the system tray clock.

Changes: `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\ShowSecondsInSystemClock = 1` (off: `0`).

Undo: Turn off the switch, or use Time Machine or X-Ray Inspector.

### Taskbar button combining

Controls when open windows are grouped into one taskbar button using a three-option selector, then restarts File Explorer.

Options:

- Always: removes `TaskbarGlomLevel` so Windows always combines buttons and hides window titles.
- When Full: sets `TaskbarGlomLevel = 1` so buttons combine only when the taskbar runs out of space.
- Never: sets `TaskbarGlomLevel = 2` so each open window has its own labeled button.

Changes: `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarGlomLevel` (`DWord`) and restarts `explorer.exe`.

Undo: Select Always, or use Time Machine or X-Ray Inspector.

### Title bar window shake

Minimizes all other open windows when you grab a title bar and shake it.

Changes: `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\DisallowShaking = 0` (off: `1`).

Undo: Toggle the switch, or use Time Machine or X-Ray Inspector.

### Sudo for Windows

Configures the native `sudo` command elevation mode on Windows 11 24H2 and newer using a four-option selector.

Options:

- Disabled: removes `Enabled` so the `sudo` command is off.
- New Window: sets `Enabled = 1` to run elevated commands in a separate console window.
- Input Closed: sets `Enabled = 2` to run inline with standard input closed.
- Inline: sets `Enabled = 3` to run elevated commands directly in the current terminal.

Changes: `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Sudo\Enabled` (`DWord`).

Undo: Select Disabled, or use Time Machine or X-Ray Inspector.

Note: Requires administrator rights. Requires Windows 11 24H2 or newer.

## Performance

These controls appear at the bottom of the Preferences tab.

### Add the Ultimate Performance power plan

Duplicates Windows' built-in Ultimate Performance scheme template (`e9a42b02-d5df-448d-aa00-03f14749eb61`) if no copy exists yet, then sets it as the active power plan. Click Run when you want Windows' Ultimate Performance power scheme added and enabled.

Changes: Creates a copy of the Ultimate Performance power scheme (`e9a42b02-d5df-448d-aa00-03f14749eb61`) if needed and sets it as the active power plan.

Undo: Click Run on Remove the Ultimate Performance power plan. Time Machine does not reverse this automatically.

### Remove the Ultimate Performance power plan

Deletes every copied Ultimate Performance power plan from Windows. If one of those copies is active, it switches to the Balanced power plan (`381b4222-f694-41f0-9685-ff5bb260df2e`) first. Click Run to delete copied Ultimate Performance plans and return to Balanced if needed.

Changes: Switches the active power plan to Balanced (`381b4222-f694-41f0-9685-ff5bb260df2e`) if needed and deletes every copied Ultimate Performance plan.

Undo: Click Run on Add the Ultimate Performance power plan. Time Machine does not reverse this automatically.

## AppX Packages

Every removal on the AppX Packages tab removes the package for all users and deprovisions its family so new accounts do not receive it. AppX removals do not create Time Machine snapshots.

Undo: Tick the package and click Install, which runs `winget install <Store ID>`. Packages without a Store ID cannot be reinstalled from WindowCraft.

| Package | Package ID | Store ID | Note |
| --- | --- | --- | --- |
| Feedback Hub | `Microsoft.WindowsFeedbackHub` | `9NBLGGH4R32N` |  |
| Get Help | `Microsoft.GetHelp` | `9PKDZBMV1H3T` |  |
| Outlook for Windows | `Microsoft.OutlookForWindows` | `9NRX63209R7B` |  |
| Microsoft Teams | `MSTeams` | `XP8BT8DW290MPQ` |  |
| Clipchamp | `Clipchamp.Clipchamp` | `9P1J8S7CCWWT` |  |
| Microsoft 365 | `Microsoft.MicrosoftOfficeHub` | `9WZDNCRD29V9` |  |
| Media Player | `Microsoft.ZuneMusic` | `9WZDNCRFJ3PT` |  |
| Bing Search | `Microsoft.BingSearch` | `9NZBF4GT040C` |  |
| Quick Assist | `MicrosoftCorporationII.QuickAssist` | `9P7BP5VNWKX5` |  |
| Dev Home | `Microsoft.Windows.DevHome` | `9N8MHTPHNGVV` |  |
| Mobile Devices | `MicrosoftWindows.CrossDevice` | `9NTXGKQ8P7N0` | Removing this stops phone camera streaming, file sharing, and hotspot linking |
| To Do | `Microsoft.Todos` | `9NBLGGH5R558` |  |
| Power Automate | `Microsoft.PowerAutomateDesktop` | `9NFTCH6J7FHV` |  |
| Phone Link | `Microsoft.YourPhone` | `9NMPJ99VJBWV` |  |
| Sticky Notes | `Microsoft.MicrosoftStickyNotes` | `9NBLGGH4QGHW` |  |
| Sound Recorder | `Microsoft.WindowsSoundRecorder` | `9WZDNCRFHWKN` |  |
| Clock | `Microsoft.WindowsAlarms` | `9WZDNCRFJ3PR` |  |
| Paint | `Microsoft.Paint` | `9PCFS5B6T72H` |  |
| Notepad | `Microsoft.WindowsNotepad` | `9MSMLRH6LZF3` |  |
| Snipping Tool | `Microsoft.ScreenSketch` | `9MZ95KL8MR0L` |  |
| Copilot | `Microsoft.Copilot` | `9NHT9RB2F4HD` |  |
| Calculator | `Microsoft.WindowsCalculator` | `9WZDNCRFHVN5` |  |
| Camera | `Microsoft.WindowsCamera` | `9WZDNCRFJBBG` |  |
| Photos | `Microsoft.Windows.Photos` | `9WZDNCRFJBH4` |  |
| News | `Microsoft.BingNews` | `9WZDNCRFHVFW` |  |
| Weather | `Microsoft.BingWeather` | `9WZDNCRFJ3Q2` |  |
| Xbox App | `Microsoft.GamingApp` | `9MV0B5HZVK9Z` |  |
| Xbox Game Bar | `Microsoft.XboxGamingOverlay` | `9NZKPSTSNW4P` |  |
| Xbox Identity Provider | `Microsoft.XboxIdentityProvider` | `9WZDNCRD1HKW` | Removing this may break Microsoft account sign-in for non-Xbox games and apps that rely on this authentication pipeline |
| Xbox Speech To Text Overlay | `Microsoft.XboxSpeechToTextOverlay` | none |  |
| Xbox TCUI | `Microsoft.Xbox.TCUI` | none | Removing this may break Microsoft account authentication in games and apps that do not otherwise require the Xbox app |
| Start Experiences App | `Microsoft.StartExperiencesApp` | `9PC1H9VN18CM` |  |
| Solitaire Collection | `Microsoft.MicrosoftSolitaireCollection` | none |  |
| Movies & TV | `Microsoft.ZuneVideo` | `9WZDNCRFJ3P2` |  |
