<!-- Made by Nordan -->
# WindowCraft VM Test Plan

Use a disposable Windows 11 Pro VM with a standard checkpoint. The Windows test guest is WCTest on Hyper-V, generation 2, with Secure Boot and a virtual TPM. Use a second empty VM to boot the ISO. Sections 11 and 12 run on disposable GitHub-hosted Windows runners.

> [!WARNING]
> Run system changes inside the test guest. Restore the checkpoint between destructive cases. A Hyper-V virtual disk uses SCSI, so skip the actual USB write here. Never use a host disk as a substitute.

---

## Preparation

### 1. Build and copy the binaries
- [ ] Compile the test executables first. After building the tests, build the release executables again.
  ```powershell
  cargo test --release --locked --workspace --no-run
  cargo build --release --locked
  ```
- [ ] Copy `target\release\windowcraft.exe` and `target\release\windowcraft-cli.exe` into the VM (for example to `C:\Test\windowcraft.exe` and `C:\Test\windowcraft-cli.exe`). The binaries are self-contained and embed the JSON catalog at compile time.
- [ ] Compare the SHA-256 hashes of both executables and the source ISO on both sides. Check the product versions of both executables.
- [ ] In the guest, run the ordinary test executables first. Run each ignored `live_vm` case by name with `--ignored --exact <test-name> --nocapture --test-threads=1`. Set `WINDOWCRAFT_LIVE_VM=1` in the elevated guest process only. Record `WC_SKIP` and missing prerequisites separately from passes.

### 2. Take a baseline VM snapshot
- [ ] Boot the Windows 11 VM to the desktop, let initial background tasks settle, and take a hypervisor snapshot named **`Pre-WindowCraft-Clean`**. In Hyper-V use a standard checkpoint (`Checkpoint-VM -Name <vm> -SnapshotName Pre-WindowCraft-Clean`); production checkpoints do not keep the running desktop.

### 3. Verify elevation paths
- [ ] Launch `C:\Test\windowcraft.exe` as a standard (non-elevated) user.
- [ ] Verify the toolbar at the top right shows an amber `Standard user` badge.
- [ ] Click the **`Standard user`** badge (or the **`Restart as Administrator`** button on the banner if shown) and accept the UAC prompt (`ShellExecuteW` with `"runas"`).
- [ ] Confirm the new window shows a green `Administrator` badge in the toolbar and the unelevated instance closes.
- [ ] Open an unelevated PowerShell window and run:
  ```powershell
  C:\Test\windowcraft-cli.exe --preset minimal --run
  ```
  Confirm it exits with code `1` and prints:
  `error: this command changes system settings: run it from an elevated terminal`
- [ ] Open an **elevated** PowerShell (`Run as Administrator`) and keep it open for all CLI runs and verification commands below.

### Check the exit warning

- [ ] Queue one tweak, switch pages and close with X. Press Escape and verify the same item stays selected. Repeat with a profile containing a switch and a segmented choice.
- [ ] Select an uninstalled application, switch pages and press Alt+F4. Enter must keep the selection. Check the counts with a mix of tweaks, applications, AppX removals and features. Tab to the discard action and confirm.
- [ ] Check that an empty queue closes immediately. Repeat after a successful operation, a failed download and a cancelled job. Retain the unprocessed entries.
- [ ] Check Polish and English, light and dark themes, high contrast and 100%, 150% and 200% display scaling. Inspect keyboard focus and the tooltip on partial status counts.

### 4. Local storage and log paths
WindowCraft resolves its data directory via `LOCALAPPDATA` (`%LOCALAPPDATA%\WindowCraft`, falling back to `%TEMP%\WindowCraft` if `LOCALAPPDATA` is unset):

| File / Directory | Path | Purpose |
| :--- | :--- | :--- |
| Snapshot database | `%LOCALAPPDATA%\WindowCraft\timemachine.redb` | `redb` database holding `sessions`, `changes`, and `applied` tables. If corrupted, renamed to `timemachine.corrupt-<unix_timestamp>`. |
| Job log | `%LOCALAPPDATA%\WindowCraft\windowcraft.log` | Append-only job execution log. Rolls over to `windowcraft.log.old` once it exceeds 1 MiB. |
| Exported profile | `%LOCALAPPDATA%\WindowCraft\profile.json` | Written when clicking **Export Profile** in the GUI. |
| Environment report | `%LOCALAPPDATA%\WindowCraft\environment-report.json` | Written when clicking **Export Report** in the GUI (or to a custom path via `--export-report <PATH>`). |
| ISO work directory | `%LOCALAPPDATA%\WindowCraft\iso\` | Staging area for ISO Studio (`build.json`, `report.json`, `media\`, `stage\`, `mount\`, `boot_mount\`, `scratch\`, `updates\`, `drivers\`, and downloaded `Win11.iso`). |

- [ ] Before running any tweaks, confirm `%LOCALAPPDATA%\WindowCraft` is created on first launch.

---

## 1. Tweaks and Rollback through Time Machine

### Apply tweaks
- [ ] In the elevated WindowCraft GUI, open **`Tweaks & Privacy`** (`Essential` tab).
- [ ] Record the original state of `EnableActivityFeed`. Select `Stop Windows from sharing activity history` (`activity`). Check the two DWORD values in the inspector under `HKLM\SOFTWARE\Policies\Microsoft\Windows\System`.
  - `PublishUserActivities` = `0`
  - `UploadUserActivities` = `0`
- [ ] Switch to the **`Preferences`** tab:
  - Enable `Dark theme` (`dark-mode`) and `File name extensions in File Explorer` (`show-ext`).
  - Select `Disabled (Compatibility)` for `Multiplane overlay diagnostics` (`multiplane-overlay`) where available. Record an unavailable item as skipped.
- [ ] Choose `Run Tweaks`. Test the inspector's single-item action separately.

### Verify with independent commands
- [ ] Run in elevated PowerShell / Command Prompt:
  ```cmd
  reg query "HKLM\SOFTWARE\Policies\Microsoft\Windows\System" /v EnableActivityFeed
  reg query "HKLM\SOFTWARE\Policies\Microsoft\Windows\System" /v PublishUserActivities
  reg query "HKLM\SOFTWARE\Policies\Microsoft\Windows\System" /v UploadUserActivities
  reg query "HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Themes\Personalize" /v AppsUseLightTheme
  reg query "HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Themes\Personalize" /v SystemUsesLightTheme
  reg query "HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced" /v HideFileExt
  reg query "HKLM\SOFTWARE\Microsoft\Windows\Dwm" /v OverlayTestMode
  ```
- [ ] `EnableActivityFeed` retains its initial state. `PublishUserActivities`, `UploadUserActivities`, `AppsUseLightTheme`, `SystemUsesLightTheme` and `HideFileExt` are zero. When selected, `OverlayTestMode` is 5.
- [ ] Verify `%LOCALAPPDATA%\WindowCraft\timemachine.redb` and `%LOCALAPPDATA%\WindowCraft\windowcraft.log` exist and contain the completed session entry.

### Verify rollback
- [ ] Open the **`Time Machine`** module in the sidebar.
- [ ] Click the latest session row to expand its recorded changes. Confirm each change shows the registry path, `before -> after`, and current `live` state.
- [ ] Click the per-change undo button on `OverlayTestMode` (`RollbackChange`) and verify `reg query "HKLM\SOFTWARE\Microsoft\Windows\Dwm" /v OverlayTestMode` reports that the value was restored to its prior state (or removed if it did not exist before).
- [ ] Click **`Roll Back`** on the session row and confirm **`Roll Back`** in the modal dialog.
- [ ] Re-run the `reg query` commands above.
- [ ] **Expected result:** All registry values written during the session are restored to their exact pre-session values (or deleted if `before` was `Absent`), and the session badge in Time Machine changes to **`Rolled back`**. If a session includes operations that could not be reversed, Time Machine lists those items and marks the session **`Partly rolled back`**.

### Verify the classic menu after an upgrade

- [ ] Run `t20_classic_menu_upgrade_preserves_both_originals` in a fresh guest. It applies the old one-entry tweak, then the current two-entry version. Check both rollback orders and the inspector. Repeating the rollback must leave both original values intact.
- [ ] Apply the current tweak and another setting together. Roll back the earlier menu session. Verify the other setting stays applied and its session still has a Roll Back button.
- [ ] After Explorer restarts, right-click a file and compare the menu with the one shown before applying the tweak. Repeat after rollback.

---

## 2. Drift Detection

### Create a baseline and induce drift
- [ ] Apply `activity` again from Tweaks & Privacy.
- [ ] Confirm no drift is reported initially:
  ```powershell
  C:\Test\windowcraft-cli.exe --check-drift
  ```
  **Expected result:** Prints `No drift detected.` and exits with code `0`.
- [ ] Simulate a policy change outside WindowCraft.
  ```cmd
  reg add "HKLM\SOFTWARE\Policies\Microsoft\Windows\System" /v PublishUserActivities /t REG_DWORD /d 1 /f
  ```

### Verify drift detection (CLI and GUI)
- [ ] Run the CLI drift check:
  ```powershell
  C:\Test\windowcraft-cli.exe --check-drift
  ```
  Check for a single drift entry with `PublishUserActivities`, expected 0 and found 1. The report exits with code 0.
- [ ] In the GUI, navigate to **`Time Machine`** (or click **`Scan`**).
- [ ] **Expected result:** An amber drift banner appears at the top (`1 applied tweak was reset by Windows Update or another tool`) with a **`Re-apply`** button, and the **`Configuration Drift`** section lists `Activity History - Disable`.

### Verify drift repair and baseline preservation
- [ ] Repair the drifted value either by clicking **`Re-apply`** in the GUI or by running:
  ```powershell
  C:\Test\windowcraft-cli.exe --check-drift --fix
  ```
- [ ] Verify the repaired registry value:
  ```cmd
  reg query "HKLM\SOFTWARE\Policies\Microsoft\Windows\System" /v PublishUserActivities
  ```
  Verify that `PublishUserActivities` is zero again and the next check reports no drift.
- [ ] In **`Time Machine`**, roll back the **original** session that first applied `Activity History - Disable`.
- [ ] Run `reg query "HKLM\SOFTWARE\Policies\Microsoft\Windows\System" /v PublishUserActivities`.
- [ ] **Expected result:** Because `repair_drift` preserves the original `baseline_session`, rolling back the original session restores the true pre-tweak baseline.

---

## 3. Services

### Apply service startup changes
- [ ] Record startup type, delayed start and running state before the test and after applying `Set background services to manual or disabled` (`services`).

  ```powershell
  $names = 'CscService','MapsBroker','RemoteRegistry','RetailDemo','DiagTrack','StorSvc','SharedAccess'
  Get-CimInstance Win32_Service | Where-Object Name -in $names |
      Select-Object Name, StartMode, DelayedAutoStart, Started
  ```

- [ ] For installed services, expect manual startup for `MapsBroker` (disabled if it was disabled before) and disabled startup for `CscService`, `RemoteRegistry` and `RetailDemo`. The other three services keep their original startup settings.
- [ ] Separately toggle an unprotected third-party service in Inspector. Undo and compare its original startup type and delayed start flag. Check the publisher filter with an unsigned test service in a test folder.

### Verify protected-services guard
WindowCraft hard-blocks disabling seven critical services (`RpcSs`, `DcomLaunch`, `LSM`, `BFE`, `mpssvc`, `WinDefend`, `ProfSvc`):
- [ ] With Microsoft services visible, check that protected rows have no disable action.
- [ ] Create `C:\Test\protected-service.json`:
  ```json
  {
    "version": 1,
    "services": [
      { "name": "WinDefend", "startup": "Disabled", "original": "Automatic" }
    ]
  }
  ```
- [ ] Run:
  ```powershell
  C:\Test\windowcraft-cli.exe --config C:\Test\protected-service.json --run
  ```
- [ ] **Expected result:** The command exits with code `1`, refuses the change with `service 'WinDefend' is protected and cannot be disabled`, and `sc qc WinDefend` confirms `WinDefend` was not modified.

### Verify rollback
- [ ] Roll back the `services` session. Repeat the query and compare startup types and delayed start with the initial values.

---

## 4. AppX Removal

> [!IMPORTANT]
> **Cannot be rolled back automatically:** Removed AppX packages and deprovisioned system apps are not restored by Time Machine rollback. Reinstallation requires Microsoft Store / `winget` network access or restoring the VM snapshot.

### Remove an AppX package
- [ ] Verify a candidate package is currently present (for example `Microsoft.WindowsFeedbackHub` or `Clipchamp.Clipchamp`):
  ```powershell
  Get-AppxPackage -AllUsers *WindowsFeedbackHub*
  Get-AppxProvisionedPackage -Online | Where-Object DisplayName -like "*WindowsFeedbackHub*"
  ```
- [ ] Select `Feedback Hub` (`microsoft-windows-feedback-hub`) under AppX Packages. Cancel the removal and verify the package remains installed. Repeat and confirm.
- [ ] In a separate checkpoint save `{"version":1,"appx_remove":["microsoft-windows-feedback-hub"]}` to `C:\Test\appx.json`. Run `windowcraft-cli.exe --config C:\Test\appx.json --run`. Verify refusal before any write. Repeat with `--confirm-item microsoft-windows-feedback-hub`.

### Verify with independent commands
- [ ] Run in elevated PowerShell:
  ```powershell
  Get-AppxPackage -AllUsers *WindowsFeedbackHub*
  Get-AppxProvisionedPackage -Online | Where-Object DisplayName -like "*WindowsFeedbackHub*"
  ```
- [ ] **Expected result:** Both commands return no output (`RemovePackageWithOptionsAsync` with `RemoveForAllUsers` and `DeprovisionPackageForAllUsersAsync` succeeded).

### Verify rollback limitation and manual reinstall path
- [ ] Open **`Time Machine`** and inspect the session. Confirm AppX removal does not record a reversible registry/service snapshot.
- [ ] When online, try reinstalling Feedback Hub from the Store. Verify the resulting package family. A link or a successful process launch alone does not count as a reinstall.

---

## 5. DISM Features

> [!NOTE]
> Rollback behaviour: Time Machine records each feature with its state before WindowCraft enabled it. A rollback disables the features that were off before and leaves those that were on, and it reverts registry entries attached to the feature (for example `EnablePeriodicBackup` on `reg-backup`, whose rollback also deletes the `AutoRegBackup` task). Parent features that DISM enabled along with a requested one stay on.

### Enable a Windows Optional Feature
- [ ] Record the current states of `VirtualMachinePlatform` and `Microsoft-Windows-Subsystem-Linux` with `Get-WindowsOptionalFeature -Online -FeatureName <name>`. Record the backup task and `EnablePeriodicBackup` before the test.
- [ ] Select `Turn on Windows Subsystem for Linux (WSL)` (`wsl`) and `Schedule daily registry backups` (`reg-backup`) under Windows Optional Features.
- [ ] Click **`Install Features`** in the bottom floating dock.
  - *CLI alternative:* save `{"version":1,"features":["wsl","reg-backup"]}` to `C:\Test\features.json` and run `C:\Test\windowcraft-cli.exe --config C:\Test\features.json --run`.

### Verify with independent commands
- [ ] Repeat both feature queries. Verify that DISM reports enabled or enable pending. For a pending result, reboot and check again. Check `EnablePeriodicBackup = 1` and query the `AutoRegBackup` task.

### Verify rollback scope
- [ ] Roll back the feature session in **`Time Machine`**.
- [ ] Verify `reg query "HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Configuration Manager" /v EnablePeriodicBackup` reverts `EnablePeriodicBackup`.
- [ ] Verify that rolling back `reg-backup` deletes the `AutoRegBackup` scheduled task:
  ```cmd
  schtasks /query /tn "AutoRegBackup"
  ```
  Check for an absent task by name or by exit code. Record any pre-existing task separately.
- [ ] Verify `Get-WindowsOptionalFeature -Online -FeatureName Microsoft-Windows-Subsystem-Linux` reports `Disabled` or `DisablePending`, and that a feature which was on before the session is still on.
- [ ] Verify the session in Time Machine displays **`Rolled back`**.

---

## 6. Windows Update Policy Modes

### Mode A: `Security / Recommended` (`id: "security"`)
- [ ] Open the **`Windows Updates`** module in the sidebar.
- [ ] On the **`Security / Recommended`** card, click **`Apply`**.
  - *CLI alternative:* save `{"version":1,"update_mode":"security"}` to `C:\Test\wu-sec.json` and run `C:\Test\windowcraft-cli.exe --config C:\Test\wu-sec.json --run`.
- [ ] Verify with independent commands:
  ```cmd
  reg query "HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate"
  reg query "HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU"
  reg query "HKLM\SOFTWARE\Policies\Microsoft\Windows\DriverSearching" /v DontSearchWindowsUpdate
  ```
- [ ] **Expected result:**
  - `DeferFeatureUpdates` = `0x1`, `DeferFeatureUpdatesPeriodInDays` = `0x16d` (`365`)
  - `DeferQualityUpdates` = `0x1`, `DeferQualityUpdatesPeriodInDays` = `0x4` (`4`)
  - `ExcludeWUDriversInQualityUpdate` = `0x1`
  - `AU\AUOptions` = `0x3`. `AU\NoAutoRebootWithLoggedOnUsers` is absent. Check the same values with Stay on this Windows version. Default removes both.
  - `DontSearchWindowsUpdate` = `0x1`
  - Check that `PreventDeviceMetadataFromNetwork` kept its original value. Apply Stay on this Windows version and compare the target with the VM's `DisplayVersion`. Check the [mode table](guide/updates.md) before returning to Security.

### Mode B: `Disable ALL Updates` (`id: "disabled"`)
- [ ] First verify the unattended CLI safety guard. Save `{"version":1,"update_mode":"disabled"}` to `C:\Test\wu-dis.json` and run:
  ```powershell
  C:\Test\windowcraft-cli.exe --config C:\Test\wu-dis.json --run
  ```
  **Expected result:** Exits with code `1` and fails with `operation 'Disable ALL Updates' requires explicit user confirmation` because unattended profiles do not pass `confirm_destructive = true`.
- [ ] In the GUI **`Windows Updates`** module, click **`Apply`** on **`Disable ALL Updates`**.
- [ ] Verify the confirmation modal **`Disable all Windows Updates?`** appears; click **`Disable Updates`**.
- [ ] Verify with independent commands:
  ```cmd
  reg query "HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU" /v NoAutoUpdate
  sc qc wuauserv
  sc qc BITS
  sc qc UsoSvc
  schtasks /query /tn "\Microsoft\Windows\WindowsUpdate\"
  ```
- [ ] **Expected result:**
  - `NoAutoUpdate` is `0x1`.
  - `wuauserv`, `BITS`, and `UsoSvc` show `START_TYPE : 4  DISABLED` and are stopped.
  - Check available update tasks. Record each protected task Windows refused to change.
  - Compare the SoftwareDistribution folder with the reported cache cleanup. Record skipped files. Undo cannot recover deleted files.

### Mode C: `Default` (`id: "default"`) and Time Machine Rollback
- [ ] In **`Time Machine`**, roll back the **`Update Mode: Disable ALL Updates`** session (or click **`Apply`** on the **`Default`** card in **`Windows Updates`**).
- [ ] Re-run the `reg query`, `sc qc`, and `schtasks` commands above.
- [ ] **Expected result:**
  - Selecting **`Default`** removes the policy values, sets `BITS` and `wuauserv` to `DEMAND_START` (`Manual`), sets `UsoSvc` to `AUTO_START` (`Automatic`), and re-enables the tasks in the six Windows Update task folders.
  - Rolling back via **`Time Machine`** restores the exact prior session state (for example returning from `Disable ALL Updates` to `Security / Recommended`).

---

## 7. BitLocker

> [!CAUTION]
> **Cannot be rolled back:** BitLocker decryption (`disable-bit-locker`) is marked `irreversible: true` in the catalog. Once decryption starts via WMI `Win32_EncryptableVolume.Decrypt`, Time Machine cannot re-encrypt the volume.

### Trigger BitLocker decryption
- [ ] Check the guest OS volume's current encryption state:
  ```cmd
  manage-bde -status C:
  ```
- [ ] Select `Turn off BitLocker` (`disable-bit-locker`). Check the warning before continuing. A fully decrypted volume cannot verify a transition. Use a fresh, encrypted guest for that test.

### Verify with independent commands
- [ ] Run in elevated Command Prompt:
  ```cmd
  manage-bde -status C:
  ```
- [ ] **Expected result:**
  - If `C:` was encrypted, `Conversion Status` changes to **`Decryption in Progress`** or **`Fully Decrypted`**, and `Percentage Encrypted` decreases toward `0.0%`.
  - If `C:` was already unencrypted (common on default VM disks), `Conversion Status` stays **`Fully Decrypted`**.
- [ ] Open the inspector for `Turn off BitLocker`. Verify the warning and the absence of an undo action.

---

## 8. ISO Studio Pipeline (`t08_iso_studio_build`)

### Automated VM test (`t08`)
The live test `t08_iso_studio_build` in `crates/windowcraft-app/tests/live_vm.rs` exercises the 13-stage offline builder and keeps the work files (`%LOCALAPPDATA%\WindowCraft\iso\media`) for `t09_usb_guard_and_write`.

Set the environment variables in an elevated PowerShell session before running `t08`:
- `WINDOWCRAFT_LIVE_VM=1`
- `WINDOWCRAFT_LIVE_ISO`: path to a stock Windows 11 ISO (for example `C:\Test\Win11.iso`)
- `WINDOWCRAFT_LIVE_OUT`: output ISO path under `C:\WC\out` (for example `C:\WC\out\Win11-Custom.iso`)
- `WINDOWCRAFT_LIVE_MODE`: `lite` (default), `core`, or a path to a recipe `.json` file
- `WINDOWCRAFT_LIVE_COMPRESSION` set to `fast` (default), `max` or `recovery`
- `WINDOWCRAFT_LIVE_BOOT=1` for a 700 MB limit, driver injection, a smaller boot image and a resume to a fresh destination. Put the final destination on a different volume to exercise the cross-volume copy. Check both hashes. Leave this flag unset to test a direct build.

The live test builds without a first-logon app. To test the app bundle, use the actual release executable in the GUI.

### Manual GUI steps
- [ ] Open `ISO Studio` in the sidebar.
- [ ] Open a local Windows 11 ISO. Confirm that Windows 11 Pro is selected where available. Edit the source and verify the edition list clears. Change the source behind the same path and verify a mismatched edition cannot start a build.
- [ ] Compare Lite, Core and Custom. Inspect the confirmation for Core, hardware checks and automatic encryption. Check that the last two choices are independent and require Custom.
- [ ] Select the compression and options. For a bundle, select applications first. Inspect the first-logon and driver options. Choose a new output file. Keep work files for Section 9.
- [ ] Try an existing test output, an invalid destination and cancellation during export. Check the original file hash after each failure. Resume with a new destination. Check that the report describes the published image.

### Verify staged artifacts, report, and output ISO
- [ ] Inspect the generated files in `%LOCALAPPDATA%\WindowCraft\iso\media\`:
  ```powershell
  Get-Item "$env:LOCALAPPDATA\WindowCraft\iso\media\autounattend.xml"
  Get-Content "$env:LOCALAPPDATA\WindowCraft\iso\media\sources\ei.cfg"
  Test-Path "$env:LOCALAPPDATA\WindowCraft\iso\media\sources\PID.txt"
  Get-Item "$env:LOCALAPPDATA\WindowCraft\iso\media\sources\`$OEM`$\`$`$\Setup\Scripts\SetupComplete.cmd"
  Test-Path "$env:LOCALAPPDATA\WindowCraft\iso\media\sources\`$OEM`$\`$`$\Setup\Scripts\WindowCraft"
  ```
- [ ] Expected result:
  - `autounattend.xml` contains `<Key>/IMAGE/INDEX</Key>`, `<Value>1</Value>`, and `HideOnlineAccountScreens`, and does not contain `DiskConfiguration`, `WillWipeDisk`, `<ProductKey>`, `<Password>`, or `AutoLogon`.
  - `sources\ei.cfg` contains `[EditionID]` followed by the selected edition ID and `[Channel]` `Retail`.
  - `sources\PID.txt` returns `False`.
  - `SetupComplete.cmd` and the first logon command both check `WindowCraftOobePause` before deleting the temporary `NoAutoUpdate` value. Neither removes an existing policy. With the `windows-update` group selected, neither command changes the policy. Check that the first successful cleanup removes the marker under `HKLM\SYSTEM\Setup`.
  - When dark mode is enabled, `SetupComplete.cmd` writes the theme values into `Users\Default\NTUSER.DAT`.
  - `sources\$OEM$\$$\Setup\Scripts\WindowCraft\` contains `profile.json` and `windowcraft.exe` when `Bundle selected applications` was enabled.
- [ ] Verify `report.json` next to the ISO (and in `%LOCALAPPDATA%\WindowCraft\iso\report.json`) has `iso_sha256` equal to the SHA-256 of the built ISO:
  ```powershell
  $r = Get-Content -Raw C:\WC\out\report.json | ConvertFrom-Json
  $h = (Get-FileHash C:\WC\out\Win11-Custom.iso -Algorithm SHA256).Hash.ToLower()
  $r.iso_sha256 -eq $h
  ```
- [ ] Verify no WIM image is left mounted and no `WC*_*` offline hive is left loaded:
  ```powershell
  @(Get-WindowsImage -Mounted).Count
  @(Get-ChildItem HKLM:\ | Where-Object PSChildName -like 'WC*_*').Count
  ```
  Expected result: both return `0`.
- [ ] Mount the built ISO and confirm the volume label is `WIN11`:
  ```powershell
  $m = Mount-DiskImage -ImagePath C:\WC\out\Win11-Custom.iso -PassThru
  ($m | Get-Volume).FileSystemLabel
  Dismount-DiskImage -ImagePath C:\WC\out\Win11-Custom.iso
  ```
  Expected result: `WIN11`.
- [ ] Clear "ISO Studio work files" in the Cleaner while an ISO is open. The cleaner skips them and says so.

---

## 9. USB Write (`t09_usb_guard_and_write`)

> [!CAUTION]
> Cannot be rolled back: writing to a USB drive wipes all partitions on the target disk, converts it to GPT, and formats a new FAT32 partition labeled `WIN11`. Attach only a throwaway virtual USB disk to the VM.

### Automated VM test (`t09`)
The automated case requires Hyper-V and checks `WINDOWCRAFT_LIVE_USB_MODEL` before writing. A standard Hyper-V guest has no USB storage bus. Report a skip when the disk is unavailable. Leave the bus and identity checks in place.

### Check a disposable USB target

- [ ] For a separate, authorized manual hardware test, use only a blank test stick in an isolated test environment. Verify the USB bus and record the disk identity before starting.
  ```powershell
  Get-Disk | Select-Object Number, FriendlyName, BusType, IsSystem, Size, PartitionStyle
  ```

### Verify the USB safety guard
WindowCraft's `usb::assess` and `usb::prepare_disk` enforce four independent checks before any destructive disk I/O:
1. Bus check: rejects any disk whose `STORAGE_BUS_TYPE` is not `BusTypeUsb` (`SATA`, `NVMe`, `SCSI`, `SAS`, `Virtual`, and `Other` are excluded).
2. System disk check: rejects any disk where `is_system` is true or whose mounted drive letters include `%SystemDrive%` (`C:`).
3. Shape check: rejects disks smaller than 8 GiB, larger than 2048 GiB, or having more than 8 partitions.
4. Pre-write re-verification: right before locking volumes and zeroing partition signatures, `prepare_disk` re-queries `\\.\PhysicalDrive<N>`, re-runs `assess`, and verifies model, size, and serial number or MBR/GPT disk ID.

- [ ] In `ISO Studio` -> `6. Export`, click `Find Drives`.
- [ ] Expected result:
  - The VM's primary OS disk (`Disk 0` on `SATA`/`NVMe`/`SCSI` carrying `C:`) is never listed.
  - Only the attached virtual USB disk (`8 GiB` to `2048 GiB`, `BusType = USB`) appears in the drive list.
- [ ] (Optional boundary check) Create more than 8 small partitions on the virtual USB disk in Disk Management and click `Find Drives` again; confirm the drive is excluded until partitions are removed.

### Erase and write the virtual USB drive
- [ ] Click `Erase and Write` next to the virtual USB drive.
- [ ] Verify the confirmation modal `Erase disk <N>?` appears, displays the disk number and model string, and warns that all partitions will be wiped. Click `Erase and Write`.
- [ ] Verify job cancellation safety: closing the window during an active job prompts for confirmation, and quitting anyway cancels the job.

### Verify with independent commands
- [ ] Once the job completes, inspect the USB disk layout and contents in elevated PowerShell:
  ```powershell
  Get-Disk | Where-Object BusType -eq 'USB' | Select-Object Number, PartitionStyle, NumberOfPartitions
  Get-Partition -DiskNumber <N> | Select-Object PartitionNumber, DriveLetter, Size, Offset
  Get-Volume -DriveLetter <U> | Select-Object FileSystem, FileSystemLabel, Size
  Get-ChildItem "<U>:\"
  Get-ChildItem "<U>:\sources\install*"
  ```
  *(Replace `<N>` with the USB disk number and `<U>` with its assigned drive letter.)*
- [ ] Expected result:
  - `PartitionStyle` is `GPT` with `1` partition starting at a 1 MiB offset and capped at 32 GiB maximum.
  - `FileSystem` is `FAT32` and `FileSystemLabel` is `WIN11`.
  - `<U>:\` contains `autounattend.xml`, `setup.exe`, `sources\boot.wim`, `sources\ei.cfg`, and `sources\$OEM$\$$\Setup\Scripts\SetupComplete.cmd`.
  - If `sources\install.esd` exceeded 3800 MiB (`SWM_PART_BYTES`), it was converted to `sources\install.wim`, and if `sources\install.wim` exceeded 3800 MiB, `<U>:\sources\` contains split `.swm` parts (`install.swm`, `install2.swm`, ...) so every file fits within the 4 GiB FAT32 limit.

---

## 10. First-Logon Cleanup

### Verify OEM setup script execution and cleanup
- [ ] Boot a guest VM using the customized ISO created in Section 8 (`C:\Test\Win11-Custom.iso`).
- [ ] Allow Windows Setup to finish installation and boot into OOBE.
- [ ] Complete local account creation.
- [ ] On a build with updates paused only during setup, confirm that `NoAutoUpdate` is absent under `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU`.
- [ ] For a dark theme build, check `AppsUseLightTheme` and `SystemUsesLightTheme` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`. Both should be 0 for the first user. Inspect the desktop after a second sign-in too.
- [ ] Compare removed and retained packages with the build report. Check that Windows Advanced Settings remains installed.
- [ ] When bundling, check each selected application and the command exit code. The first-logon command waits for the application, removes its two staged files and tries to remove the empty bundle folder. Pre-existing user data and unrelated files must remain intact. Repeat offline with a failing download.

---

## 11. Installer upgrade on GitHub Actions

- [ ] Run `.github/ci/test-windows.ps1` through the Windows workflow on disposable GitHub-hosted x64 and ARM64 runners. Record the commit and the previous stable version.
- [ ] Verify the portable executable. For MSI and Setup separately, check the installed version, hash against the portable build, CLI and Start menu shortcut before and after the upgrade. Check that the marker in the data folder survives.
- [ ] Test actual history separately in WCTest with both portable binaries. Apply `activity` with 2.2.2, change `PublishUserActivities` outside the app, repair with 2.2.3 and check that `EnableActivityFeed` stays untouched. Open an old profile and verify the six retired choices are skipped.

## 12. Installer removal on GitHub Actions

- [ ] On the same disposable runners, lock the marker during silent MSI removal. Expect a failed removal with the executable still installed. Release the handle, retry and check removal of the application, CLI, shortcut and data folder. Check a normal Setup uninstall too.
- [ ] For a damaged installation only, the MSI property `WCSKIPCLEANUP=1` skips both process shutdown and data cleanup. Data left by this recovery path needs a separate cleanup.
- [ ] Check scheduled tasks and Windows Update backup folders in the separate portable purge test below. Installed applications and applied system settings survive a purge.

---

## 13. Portable Build Purge (`--purge-data`)

### Verify `--purge-data` from elevated terminal
- [ ] Copy `WindowCraft-0.1.0-x64-portable.exe` to `C:\Test\windowcraft.exe`.
- [ ] Run tweaks to generate history in `%LOCALAPPDATA%\WindowCraft`.
- [ ] Open an elevated PowerShell prompt and run:
  ```powershell
  Start-Process -Wait C:\Test\windowcraft.exe -ArgumentList "--purge-data"
  ```
- [ ] **Expected result:**
  - `%LOCALAPPDATA%\WindowCraft` is deleted for all user profiles.
  - The `AutoRegBackup` scheduled task and `*.wcbak` folders are deleted.
- [ ] Recreate test data in `%LOCALAPPDATA%\WindowCraft`.
- [ ] Open an **unelevated** PowerShell prompt and run:
  ```powershell
  Start-Process -Wait C:\Test\windowcraft.exe -ArgumentList "--purge-data"
  ```
- [ ] Check that the current user's data folder and drift-check task are gone. Other profiles and machine tasks should be unchanged.

---

## Other live cases

| Case | What to check in WCTest |
| --- | --- |
| t10, t11 | Install and remove the PowerShell profile block. Verify surrounding text, backups and the scheduled drift check. |
| t12, t13 | Run Standard from a fresh checkpoint. Check restore point order and irreversible work. Verify telemetry writes, the service and rollback separately. |
| t14 | Record the actual tweak and option counts. Compare values and service states before and after rollback. List every excluded item and reason. |
| t15 | Compare the active power plan GUID. Keep unrelated plans with matching names. |
| t16 | Check Teredo and reserved storage. Record servicing errors and retry after Windows finishes servicing. |
| t17 | Read Sticky Keys, mouse acceleration and window arrangement through SystemParametersInfo before, after and following undo. |
| t18 | Verify the folder contents, access control lists and Explorer views. |
| t19 | Read IPv4 and IPv6 server lists independently, change providers and restore the initial configuration. |

## Actions without a full rollback

| Area | Action | Why It Cannot Be Rolled Back by Time Machine | Recovery Path in VM |
| :--- | :--- | :--- | :--- |
| **AppX Removal** | Removing / deprovisioning AppX packages (`appx_remove`) | Package payloads are deleted from the system and deprovisioned for all users. | Reinstall via **`Install`** in the `AppX Packages` tab (`winget` / Microsoft Store) or restore VM snapshot. |
| **Software & Apps** | Uninstalling Win32/Store apps (`winget uninstall`) | Application binaries and uninstaller state are removed externally by `winget`. | Reinstall via **`Install Selected`** in `Software & Apps` or restore VM snapshot. |
| BitLocker | Turn off BitLocker (`disable-bit-locker`) | Time Machine cannot encrypt a volume again. | Restore the VM checkpoint. |
| USB write | Erase and Write in ISO Studio | Formatting removes the partition table and its files. | Only use expendable media. Reformatting cannot restore its contents. |

---

## What to Report Back

After completing the checklist in the VM, export the privacy-safe environment report:
```powershell
C:\Test\windowcraft-cli.exe --export-report C:\Test\environment-report.json
```
Check the generator, OS version and build, architecture, RAM, logical processor count, package manager flags and the `tweaks` map. Unknown and unavailable tweaks must be absent. Check that the report contains no user or computer name, serial number, file path or session history.

Include the following in your test report:
- [ ] **Checklist status:** Which sections passed and which checkboxes failed or behaved unexpectedly.
- [ ] **Environment report:** Attach `C:\Test\environment-report.json`.
- [ ] **Job log:** Attach `%LOCALAPPDATA%\WindowCraft\windowcraft.log` (and `windowcraft.log.old` if present).
- [ ] **Command outputs:** Paste the exact output of any failed `reg query`, `sc qc`, `Get-AppxPackage`, `dism`, `manage-bde`, or `Get-Disk` verification command alongside the error message shown in the WindowCraft banner or CLI stderr.
- [ ] **OS details:** Windows 11 edition, build number (`winver`), guest language/locale, and hypervisor used (Hyper-V host build, or the VirtualBox or VMware version for the USB section).
