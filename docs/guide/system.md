<!-- Made by Nordan -->

# System Config & Fixes

System Config & Fixes turns on Windows optional components, runs common Windows repair tools, configures the PowerShell profile and OpenSSH Server, and opens classic Windows panels.

## Page controls

### Install Features

Applies the checked Windows optional features. Each item runs in its own [Time Machine](time-machine.md) session. If a feature is unavailable on your edition of Windows, it stays checked and WindowCraft tries the next one. Canceling, missing administrator rights or a snapshot database error stops the queue.

Changes: See the selected entries under Windows Optional Features.

WindowCraft checks the requested components before enabling them. To undo an installation, roll back its session in [Time Machine](time-machine.md). WindowCraft disables components that were off beforehand and restores recorded registry values. A rollback cannot reverse `nfsadmin` settings or `bcdedit` changes.

Note: Requires administrator rights.

## Windows Optional Features

### Enable .NET Framework components

This option needs both `NetFx3` and `NetFx4-AdvSrvs`. WindowCraft checks for both before it starts and reads back the result. If one is missing, it stops before changing the other.

Windows 11 build 28000 and later use [a separate .NET Framework 3.5 installer](https://learn.microsoft.com/en-us/dotnet/framework/install/dotnet-35-windows-11).

Undo: Roll back the session in [Time Machine](time-machine.md) to disable any of these features that were off beforehand.

Note: Requires administrator rights. Windows may download feature files from Windows Update if local installation files are absent.

### Turn on Hyper-V

Turns on the Hyper-V virtualization platform and its management tools.

Changes: Enables the Windows optional feature `Microsoft-Hyper-V-All`.

Undo: Roll back the session in [Time Machine](time-machine.md) to disable `Microsoft-Hyper-V-All` if it was off beforehand.

Note: Requires administrator rights, a restart, and Windows Pro, Enterprise, or Education with hardware virtualization support.

### Turn on Windows Media Player and DirectPlay

Restores Windows Media Player and the DirectPlay API. Turn this on when older games or media software need these components.

Changes: Enables the Windows optional features `WindowsMediaPlayer`, `MediaPlayback`, `DirectPlay`, and `LegacyComponents`.

Undo: Roll back the session in [Time Machine](time-machine.md) to disable any of these features that were off beforehand.

Note: Requires administrator rights.

### Turn on Windows Subsystem for Linux (WSL)

Adds the Virtual Machine Platform and Windows Subsystem for Linux components to Windows.

Changes: Enables the Windows optional features `VirtualMachinePlatform` and `Microsoft-Windows-Subsystem-Linux`.

Undo: Roll back the session in [Time Machine](time-machine.md) to disable any of these features that were off beforehand.

Note: Requires administrator rights and a restart.

### Turn on the NFS network client

Sets up the Windows Services for NFS client components, maps anonymous access to UID and GID 0, and configures client file permissions and authentication flavors.

Changes: Enables Windows optional features `ServicesForNFS-ClientOnly`, `ClientForNFS-Infrastructure`, and `NFS-Administration`. Sets `AnonymousUID = 0` and `AnonymousGID = 0` under `HKLM\SOFTWARE\Microsoft\ClientForNFS\CurrentVersion\Default`.

WindowCraft uses [nfsadmin](https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/nfsadmin) to restart the client. If the client is already stopped, WindowCraft starts it directly. Once a stop begins, WindowCraft attempts to start the client again even if you cancel. If either command fails, the job reports the error and skips `nfsadmin client localhost config fileaccess=755 SecFlavors=+sys -krb5 -krb5i`.

Roll back the session in [Time Machine](time-machine.md) to disable the components that were off beforehand and restore both registry values. WindowCraft removes a value only if it was absent before the change. You need to restore the `nfsadmin` configuration manually.

Note: Requires administrator rights. Available on Windows editions that include the NFS client components.

### Schedule daily registry backups

Configures Windows to keep periodic Configuration Manager registry backups and adds a daily task at 00:30 to run them. The scheduled task triggers Windows' built-in idle registry backup task each night.

Changes: Sets `EnablePeriodicBackup = 1` and `BackupCount = 2` under `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Configuration Manager`. Creates a daily `SYSTEM` scheduled task `\AutoRegBackup` at 00:30 that runs `schtasks /run /i /tn "\Microsoft\Windows\Registry\RegIdleBackup"`.

Roll back this session to restore the previous registry values and remove the backup task that WindowCraft created.

Note: Requires administrator rights.

### Turn on the F8 boot recovery menu

Switches the Windows boot manager so pressing F8 during startup opens Advanced Boot Options.

Changes: Runs `bcdedit /set bootmenupolicy legacy`.

Undo: Run Turn off the F8 boot recovery menu. Time Machine does not reverse `bcdedit` automatically.

Note: Requires administrator rights.

### Turn off the F8 boot recovery menu

Returns the Windows boot manager to its standard boot menu policy.

Changes: Runs `bcdedit /set bootmenupolicy standard`.

Undo: Run Turn on the F8 boot recovery menu. Time Machine does not reverse `bcdedit` automatically.

Note: Requires administrator rights.

### Turn on Windows Sandbox

Enables Windows Sandbox so you can run isolated temporary desktop sessions.

Changes: Enables the Windows optional feature `Containers-DisposableClientVM`.

Undo: Roll back the session in [Time Machine](time-machine.md) to disable `Containers-DisposableClientVM` if it was off beforehand.

Note: Requires administrator rights, a restart, hardware virtualization, and Windows Pro, Enterprise, or Education.

## One-Click Fixes

### Synchronize system time with pool.ntp.org

WindowCraft starts Windows Time, sets `pool.ntp.org` as the manual time source and asks Windows to synchronize the clock. If the service fails to start, WindowCraft reports that error and leaves the time source unchanged.

Changes: Starts service `w32time`. Runs `w32tm /config /manualpeerlist:pool.ntp.org,0x8 /syncfromflags:manual /reliable:no /update` and `w32tm /resync /rediscover`.

If Windows reports that no time data was available, check the source with `w32tm /query /source` and the last successful sync with `w32tm /query /status`. [Windows Time](https://learn.microsoft.com/en-us/windows-server/networking/windows-time-service/windows-time-service-tools-and-settings) needs network access over UDP port 123.

Undo: Not reversible automatically. Reconfigure time sync in Windows Settings or with `w32tm`.

Note: Requires administrator rights.

### Run Sysinternals Autologon

Downloads `Autologon.exe` from `https://live.sysinternals.com/Autologon.exe`, verifies its Authenticode signature, and opens it for you. WindowCraft passes `/accepteula` when starting the tool.

WindowCraft checks that Windows trusts the downloaded file and that the publisher is Microsoft Corporation before launching `%LocalAppData%\WindowCraft\Autologon.exe`. Choose the account settings inside Autologon.

Undo: Not reversible by WindowCraft. Disable automatic sign-in inside `Autologon.exe`.

### Reset Windows Update

Run this repair when Windows Update gets stuck or fails to download updates. Choose Standard or Aggressive next to Run. Standard stops BITS and Windows Update (`wuauserv`) and renames `SoftwareDistribution\Download` to `Download.wcbak`. Aggressive also stops `AppIDSvc` and `CryptSvc` and renames `SoftwareDistribution\DataStore` and `System32\catroot2` with the same suffix. WindowCraft only stops running services and tries to restart them in reverse order even if the repair fails or you cancel it.

If another service depends on `AppIDSvc` or `CryptSvc`, Windows can [refuse to stop the service](https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-controlservice) with error 1051. Choose Standard to repair the download cache without stopping either service.

Both modes delete `%ProgramData%\Microsoft\Network\Downloader\qmgr*.dat` and clear `AccountDomainSid`, `PingID`, `SusClientId` and `SusClientIDValidation` under `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate`. They try to register nine Windows components and run `netsh winsock reset`.

Unless the Windows Update service is disabled, WindowCraft requests a scan with `usoclient StartScan` and reports a command failure. Check Windows Update in Settings for the scan results.

Undo: Not reversible automatically.

Note: Requires administrator rights. The `.wcbak` backup folders can stay on disk and take several gigabytes until you delete them manually.

### Reset the network stack

Uses `netsh` to reset the Winsock catalog and both the IPv4 and IPv6 TCP/IP stacks. If a command fails, WindowCraft still tries the remaining commands and reports the first error. Canceling stops the sequence.

Changes: Runs `netsh winsock reset`, `netsh int ipv4 reset`, and `netsh int ipv6 reset`.

Undo: Not reversible automatically.

Note: Requires administrator rights and a restart for full effect.

### Run the DISM and SFC repair scan

Checks the system drive, repairs the Windows component store and then checks protected files against the repaired store.

The commands run in this order.

1. `chkdsk %SystemDrive% /scan /perf`
2. `dism /online /cleanup-image /restorehealth`
3. `sfc /scannow`

Undo: Not reversible.

The scan requires administrator rights. The summary shows each exit code. [CHKDSK](https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/chkdsk#understanding-exit-codes) reports a clean disk with `0` and a repair with `1`. Code `2` means it ran or skipped cleanup. DISM reports completion with `0` and requests a restart with `3010`. WindowCraft marks SFC as completed on `0` and flags all other codes for each tool as "needs attention".

For details, check `%SystemRoot%\Logs\DISM\dism.log` for DISM and `%SystemRoot%\Logs\CBS\CBS.log` for [SFC](https://support.microsoft.com/en-us/windows/experience/backup-recovery/use-the-system-file-checker-tool-to-repair-missing-or-corrupted-system-files).

### Repair WinGet

Re-registers the `Microsoft.DesktopAppInstaller` AppX package for your user account to restore the `winget` command. Run this when `winget` is missing or stops working.

Changes: Re-registers `Microsoft.DesktopAppInstaller_8wekyb3d8bbwe` for the current user. If the app is running, Windows closes it first.

Undo: Not reversible automatically.

## PowerShell Profile and OpenSSH

### Install the WindowCraft PowerShell profile

Writes a built-in PowerShell 7 profile to your Documents folder. Use it if you want PSReadLine history search, a prompt that reads the git branch from `.git\HEAD` and shows `[admin]` when elevated, and ten helper commands. History search filters out lines containing `password`, `passwd`, `secret`, `token`, `apikey`, or `api_key`. The included helpers are `which`, `ll`, `touch`, `mkcd`, `grep`, `df`, `uptime`, `flushdns`, `admin`, and `reload`. Nothing is downloaded from the internet. Any existing user profile is backed up as `.bak` once.

WindowCraft writes `PowerShell\Microsoft.PowerShell_profile.ps1` inside your Documents folder. It saves the previous file as `Microsoft.PowerShell_profile.ps1.bak`. If a backup already exists or the WindowCraft profile has local edits, installation stops and keeps both files.

Undo: Run Remove the WindowCraft PowerShell profile.

### Remove the WindowCraft PowerShell profile

WindowCraft compares the entire profile with the original it installed. It keeps both files if it cannot read the profile or if the contents changed.

When the profile matches, WindowCraft restores the previous file from `Microsoft.PowerShell_profile.ps1.bak` if available. Otherwise it removes its own profile.

Undo: Run Install the WindowCraft PowerShell profile.

### Set up OpenSSH Server

Installs the OpenSSH Server Windows capability, turns on its services, opens inbound TCP port 22 in Windows Firewall, and prepares administrator SSH keys. WindowCraft sets `sshd` and `ssh-agent` to `Automatic`, starts both services, and adds an inbound TCP port 22 firewall rule. It also merges `%USERPROFILE%\.ssh\authorized_keys` into `%ProgramData%\ssh\administrators_authorized_keys` with permissions locked to `SYSTEM` and `Administrators`.

WindowCraft reads the key files before making changes. If an existing file cannot be read as UTF-8, fix it or back it up before trying again.

Changes: Adds Windows capability `OpenSSH.Server~~~~0.0.1.0`. Sets `sshd` and `ssh-agent` startup to `Automatic` and starts them. Creates firewall rule `WindowCraft OpenSSH Server (TCP 22)`. Writes `%ProgramData%\ssh\administrators_authorized_keys` with SDDL `D:P(A;;FA;;;S-1-5-18)(A;;FA;;;S-1-5-32-544)`.

Undo: Rolling back the session in [Time Machine](time-machine.md) removes only the firewall rule `WindowCraft OpenSSH Server (TCP 22)`. The OpenSSH capability, services, and `administrators_authorized_keys` stay on the system.

Note: Requires administrator rights.

## Classic Windows Panels

Clicking any row opens that classic Windows administrative tool without changing system settings. Control Panel `.cpl` applets launch through `control.exe`.

| Panel | Opens |
| --- | --- |
| Computer Management | `compmgmt.msc` |
| Control Panel | `control` |
| Mouse Properties | `control.exe main.cpl` |
| Network Connections | `control.exe ncpa.cpl` |
| Power options | `control.exe powercfg.cpl` |
| Devices and Printers | `shell:::{A8A91A66-3A7D-4424-8D24-04E180695C7A}` |
| Programs and Features | `control.exe appwiz.cpl` |
| Region | `control.exe intl.cpl` |
| Security and Maintenance | `control.exe wscui.cpl` |
| Sound | `control.exe mmsys.cpl` |
| System Properties | `control.exe sysdm.cpl` |
| Date and Time | `control.exe timedate.cpl` |
| Windows Defender Firewall | `control.exe firewall.cpl` |
| System Restore | `rstrui.exe` |
