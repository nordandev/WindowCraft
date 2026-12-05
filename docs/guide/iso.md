<!-- Made by Nordan -->

# ISO Studio

ISO Studio opens a Windows 11 ISO, applies unattended setup and privacy options, and exports a new bootable ISO or writes directly to a USB drive.

## 1. Source

ISO Studio keeps its work files and downloaded ISO inside the `iso` folder of `%LocalAppData%\WindowCraft`.

### Browse

Opens a file picker filtered to `*.iso` and puts the file path you choose into the source ISO box. Use Browse when you already have a Windows 11 ISO saved on your PC.

Undo: Clear or replace the path in the text box.

### Open

Mounts the source ISO, copies its files into `iso\media` in the data folder, and reads the available Windows 11 editions from `sources\install.wim` or `sources\install.esd`. Click Open after picking or downloading a source ISO. If an earlier session for the same source ISO stopped partway through, WindowCraft resumes from the saved step.

Changes: Writes `iso\media` and `iso\session.json` in the data folder.

Undo: Clean ISO Studio work files in the Cleaner tab of [System & Gaming Inspector](inspector.md). The Cleaner skips them while an ISO is open, so restart WindowCraft first. Cleaning this folder also deletes an ISO downloaded into it.

Note: Rejects media that has no Windows 11 image.

### Direct download URL from microsoft.com/software-download/windows11

Accepts a direct Windows 11 ISO download link. Paste a URL here when you want WindowCraft to download the ISO for you. You can also enter a hash in the adjacent Expected SHA-256 (optional) box so WindowCraft checks the file after downloading.

Undo: Clear both text boxes.

### Download

Fetches the ISO from the URL you entered, saves it to `iso\Win11.iso` in the data folder, and puts that path into the source ISO box. Click Download after pasting a direct download link. When you provide an expected SHA-256 hash, WindowCraft checks it before keeping the file.

Changes: Writes `iso\Win11.iso` in the data folder.

Undo: Delete `iso\Win11.iso` from the data folder manually, or clean ISO Studio work files in the Cleaner tab of [System & Gaming Inspector](inspector.md).

## 2. Edition

### Edition selection

Lists every edition inside the loaded install image with its index, architecture, and build number. Pick the Windows 11 edition you want the exported media to install. Your choice pins `/IMAGE/INDEX` in `autounattend.xml`, sets the answer file architecture to `amd64` or `arm64`, writes `sources\ei.cfg` with the `Retail` channel and `VL = 0`, and deletes `sources\PID.txt`.

Changes: Writes `autounattend.xml` and `sources\ei.cfg`, and deletes `sources\PID.txt`, inside `iso\media` in the data folder when you build an ISO or write to USB.

Undo: Select another edition before building or writing.

Note: Defaults to Windows 11 Pro (edition ID `Professional`) when present in the image, or the first listed edition otherwise.

## 3. Configuration

Every staged image runs `sources\$OEM$\$$\Setup\Scripts\SetupComplete.cmd` at first boot. That script removes the 14 default AppX packages plus `MSTeams`, uninstalls OneDrive, applies baseline privacy registry policies to `HKLM` and `Users\Default\NTUSER.DAT`, and disables 7 telemetry scheduled tasks.

### Bypass hardware checks

Tells Windows Setup to skip TPM 2.0, Secure Boot, CPU, RAM, and storage checks and accept the EULA. Leave this on when installing Windows 11 on hardware that fails the standard requirement checks.

Changes: Writes `BypassTPMCheck`, `BypassSecureBootCheck`, `BypassCPUCheck`, `BypassRAMCheck`, and `BypassStorageCheck` (`REG_DWORD = 1`) under `HKLM\SYSTEM\Setup\LabConfig`, plus `<AcceptEula>true</AcceptEula>`, in the `windowsPE` pass of `autounattend.xml`.

Undo: Turn off the switch before building or writing.

### Local account setup

Skips the online network requirement and hides Microsoft account sign-in screens during OOBE.

Changes: Adds `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\OOBE\BypassNRO = 1` in the `specialize` pass and `<HideOnlineAccountScreens>true</HideOnlineAccountScreens>` in the `oobeSystem` pass of `autounattend.xml`.

Undo: Turn off the switch before building or writing.

### Dark mode by default

Sets Windows OOBE and the Default user profile hive to use dark theme colors for apps and the Windows shell.

Changes: Sets `<SystemUsesLightTheme>false</SystemUsesLightTheme>` and `<UWPAppsUseLightTheme>false</UWPAppsUseLightTheme>` in `autounattend.xml`. In `SetupComplete.cmd`, loads `Users\Default\NTUSER.DAT` and sets `AppsUseLightTheme = 0` and `SystemUsesLightTheme = 0` under `Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`.

Undo: Turn off the switch before building or writing.

### Disable device encryption

Stops Windows setup from turning on automatic BitLocker device encryption.

Changes: Adds `HKLM\SYSTEM\CurrentControlSet\Control\BitLocker\PreventDeviceEncryption = 1` in the `specialize` pass of `autounattend.xml`.

Undo: Turn off the switch before building or writing.

### Pause updates during OOBE

Temporarily disables Windows Update during OOBE so setup finishes without downloading large updates mid-install. At first boot, `SetupComplete.cmd` removes the policy value so updates work again.

Changes: Adds `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU\NoAutoUpdate = 1` in the `specialize` pass of `autounattend.xml`. `SetupComplete.cmd` runs `reg delete` on that value at first boot.

Undo: Turn off the switch before building or writing.

### Inject system drivers

Exports third-party drivers from the running PC and adds them to the installation images. Turn this on when building install media for this PC or matching hardware, especially when Setup needs storage drivers to see the target disk. WindowCraft keeps the newest driver per INF name, injects `SCSIAdapter` and `HDC` drivers into `sources\boot.wim` (index 2), and injects all other exported drivers into the selected edition of `sources\install.wim`.

Changes: Writes exported drivers to `iso\drivers` in the data folder, and modifies `sources\boot.wim` and `sources\install.wim` inside `iso\media`. If the image has `sources\install.esd`, converts the selected edition to `sources\install.wim` first and removes `sources\install.esd`.

Undo: Turn off the switch before building. Once drivers are in `iso\media`, opening the same ISO resumes the saved session with the changed images. To start over, restart WindowCraft, clean ISO Studio work files in the Cleaner tab of [System & Gaming Inspector](inspector.md), then open the source ISO again.

Note: Requires administrator rights for DISM offline servicing.

### Bundle selected applications

Packs the running `windowcraft.exe` and a `profile.json` holding the apps currently ticked on the Applications page into the media. Once installation finishes, Windows removes the bundled files and WindowCraft's data folder.

Changes: Adds `sources\$OEM$\$$\Setup\Scripts\WindowCraft\windowcraft.exe` and `profile.json` inside `iso\media`. Adds `FirstLogonCommands` in `autounattend.xml` that run `windowcraft.exe --config ... --run`, `windowcraft.exe --purge-data`, and `rd /s /q` on that folder.

Undo: Turn off the switch before building or writing.

## 4. Export

### Build ISO

Creates a dual BIOS and UEFI UDF ISO with volume label `WIN11` at the chosen output path. Use Build ISO when you want to save a bootable `.iso` file on disk. Click Browse to choose a save path, which defaults to `Windows11-WindowCraft.iso`. If `oscdimg.exe` is not found in the WinGet packages folder or Windows ADK, WindowCraft installs `Microsoft.OSCDIMG` with WinGet for the build and uninstalls it when finished.

Changes: Writes the target `.iso` file and updates `iso\session.json` in the data folder.

Undo: Delete the created `.iso` file.

Note: Requires an opened ISO (Open completed) and an output path.

### Write to USB drive

Holds the Find Drives button and lists eligible USB drives with an Erase and Write button next to each one. Click Find Drives after plugging in the USB stick you want to use. Find Drives lists only physical USB drives between 8 GB and 2048 GB with at most 8 partitions that do not host Windows or the system drive letter.

Changes: Find Drives only reads disk properties.

### Erase and Write

Wipes the selected USB drive, formats it as GPT FAT32, and copies the configured Windows 11 media onto it. Click Erase and Write on the USB drive you want to turn into an installer. WindowCraft asks for confirmation ("Erase disk <number>?") and checks the drive's model, size, and serial number or MBR/GPT disk ID right before wiping. It zeroes the first 4 MB of the drive and creates a single GPT FAT32 partition labeled `WIN11`, capped at 32 GB. Before copying the media, WindowCraft converts `sources\install.esd` above 3.8 GB to `sources\install.wim` and splits `sources\install.wim` above 3.8 GB into `install.swm` files.

Changes: Destroys all partitions and data on the selected USB drive, writes Windows 11 installation media to it, and updates `iso\session.json` in the data folder.

Undo: Not reversible.

Note: Requires administrator rights and an opened ISO. Drives with no serial number and no partition table are rejected for safety.
