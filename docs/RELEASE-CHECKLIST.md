<!-- Made by Nordan -->
# Release checklist

## WindowCraft 2.3.0

The [release candidate](https://github.com/nordandev/WindowCraft/actions/runs/52834710429) passed 808 x64 release tests and skipped 52 opt-in tests. Four rendering tests passed separately. Clippy, the ARM64 cross-check and the locked release builds passed. Both native runners opened the portable app, upgraded MSI and Setup from 2.2.6 and removed each installation. A locked data file blocked MSI removal on both architectures. See the [release notes](RELEASE-NOTES-2.3.0.md).

On Windows 11 Pro x64 build 26300.10251 in WCTest, the first folder menu opened in 5.5 seconds before any tweaks. The next baseline run waited for the menu to close between clicks. All 30 attempts across two folders and a file opened in 400 ms or less. The test stopped before applying Standard. Neither the menu after restart nor System Restore after disk cleanup was verified. The full ISO build and boot test did not run.

The registry sandbox checked that applying and rolling back Standard preserved folder views, Explorer history and menu handlers. The eight public screenshots use the dark theme. The converter fixture matches the [File converter 1.1.0 release](https://github.com/nordandev/WindowCraftExtensions/releases/tag/file-converter-v1.1.0).

## WindowCraft 2.2.6

The Windows x64 release tests passed 775 checks and skipped 52 opt-in tests. Clippy passed with warnings treated as errors. The Windows ARM64 cross-check covered all targets. The locked x64 release build passed after the tests. See the [release notes](RELEASE-NOTES-2.2.6.md) and [performance review](PERFORMANCE-2.2.6.md).

The two rendering tests produced 30 light and dark previews. Of these, 26 matched 2.2.5 byte for byte. Each of the four Settings images differed by 43 pixels in the final digit of the version. A separate test compared the two lines in a row at four widths and 150% scaling. Tests also checked a click after scrolling, an interrupted click during search, changing filters, switching package managers and redrawing the cached list in another theme.

After the last change to Extensions, both new regression tests passed. They check when a scan starts and whether a late result can re-enable actions. All 22 English and Polish extension previews matched 2.2.5 byte for byte. The README screenshot of Settings now shows 2.2.6.

In WCTest, six checks passed on the final x64 build. Starting on Applications left a test extension's previous folder intact. Starting on Extensions restored the folder and preserved the test file. Both windows opened and closed normally.

Before that change, the host benchmarks covered all nine pages at 100% and 150% scaling. Including input and engine work, throughput rose by 94% with software rendering and about 50% with Direct3D 12 on an RTX 2060. The two Direct3D 12 blocks gave 1.57x and 1.49x. A separate check compared 72 static image pairs on both renderers. Only the version digit changed.

On Windows 11 x64 build 26300 in WCTest, five live tests passed. They covered single-row and session rollback, drift repair, service settings, the Standard preset and both rollback orders for the classic menu. The Standard preset skipped two unavailable tweaks, `consumer-features` and `wpbt`. It created one restore point and restored the watched values. The session ended as `PartlyRolledBack`. The preset includes deleting temporary files.

The longer WCTest run checked 80 variants of 51 reversible tweaks. It excluded 28 protected, retired, unavailable or separately tested tweaks. That run preceded the final rendering changes and the change to how Time Machine clears tracking rows after rollback. All five focused live tests passed again after those changes.

Before the last change to Extensions, the x64 build passed the CLI version and help checks in WCTest. The GUI switched between Chocolatey and WinGet, filtered browsers and selected Firefox after scrolling. Ctrl+K and a search followed by Esc returned to the top with Firefox still selected. Clearing the selection and opening the Brave inspector also worked.

In WCTest, 20 warm launches per version gave a median time to page content of 333.5 ms in 2.2.5 and 286.5 ms in 2.2.6. One earlier run just after restoring the VM took 7.4 seconds to open a 2.2.6 window. Two more checks after restoring the same checkpoint completed all 44 launches. The longest wait for a window reached 4.7 seconds in 2.2.5 and 7.8 seconds in 2.2.6. The cause remains unknown. These timings preceded the final change to Extensions.

Check the main and tag workflows separately on Windows x64 and ARM64, including Portable, MSI and Setup. Full ISO servicing, boot, physical USB writes, windowed GPU latency and Narrator remain unverified for this version.

## WindowCraft 2.2.5

On Windows 11 Pro 26H2 x64, build 26300.10251, WCTest ran the release profile tests. The standard run passed 754 tests and ignored 48. Two separate rendering tests produced 30 light and dark previews. Clippy passed with warnings treated as errors. The Windows ARM64 cross-check passed. See the [release notes](RELEASE-NOTES-2.2.5.md).

WCTest used the released 2.2.4 x64 portable build to create a snapshot for the classic menu. The 2.2.5 build then applied the menu and lock screen settings from a WinUtil profile. The app and CLI listed both unknown items. The CLI rejected malformed profiles without changing either setting.

Time Machine restored the original menu in both rollback orders. Rolling back the older session first left the lock screen change active until the second rollback. File Explorer showed the default menu again and the CLI reported no drift. The inspector, single-row undo, drift repair and service checks also passed. MapsBroker stayed disabled when it started that way.

Before the version bump, the live rollback test covered 80 variants of 51 reversible tweaks and excluded 28 tweaks. WCTest also checked the OpenCode ID with WinGet, the BlurAutoClicker link, the FOSS flags and the repair description in all eight languages.

The [main build](https://github.com/nordandev/WindowCraft/actions/runs/51584816529) passed on Windows x64 and ARM64. Both runners started the portable app, upgraded MSI and Setup from 2.2.4 and removed each installation. The MSI checks confirmed that a locked data file blocked removal. All 20 page previews matched the WCTest renders.

The [release workflow for v2.2.5](https://github.com/nordandev/WindowCraft/actions/runs/51587527794) repeats those checks on the tag before publishing the packages.

## WindowCraft 2.2.4

On Windows x64, 746 tests passed and 47 were ignored in the release profile. The two separate rendering tests produced 30 light and dark previews. Clippy passed with warnings treated as errors. The Windows ARM64 cross-check passed. See the [release notes](RELEASE-NOTES-2.2.4.md).

WCTest ran the app tests again on Windows 11 Pro 26H2 x64, build 26300.10251. Three extension tests needed their JSON files at the original build path. With those files in place, 193 tests passed and 11 were ignored.

The x64 release build passed the CLI version and help checks in WCTest. Ctrl+K opened search from the collapsed sidebar while a page tip was visible. Ctrl+K and Ctrl+F also worked with the Ukrainian keyboard layout. Esc cleared the query and left the inspector open. The next Esc closed it.

Esc during a fast scroll and Ctrl+A followed by Backspace both returned to the top of the page. Selecting Feedback Hub opened the AppX Packages tab with its full label visible at 1024 px. The layout test covered all eight languages at 980, 1024 and 1280 px.

## WindowCraft 2.2.3

In Hyper-V, 740 tests passed on Windows 11 Pro 26H2 x64, build 26300.10251. The live checks covered 80 variants of 51 reversible tweaks. Other runs checked profile import, app installation, rollback, update modes, DNS, UAC and the warning about pending selections. See the [release notes](RELEASE-NOTES-2.2.3.md).

ISO Studio built a Polish Windows 11 Pro image from build 26300.9457. After a size limit stopped publication, the build resumed to a second NTFS volume. Both copies had the same SHA-256. A fresh installation showed that changing the Default profile alone left the first account in light mode. Setting the two theme values at first sign-in fixed it. The dark theme stayed on after a restart. Those two installations used the first build and a repacked image with the updated answer file. The final image passed the build and mount checks. It has not been booted.

The [main build](https://github.com/nordandev/WindowCraft/actions/runs/51171502345) passed on GitHub Actions. On x64 and ARM64, the runners tested the portable build, upgraded MSI and Setup from 2.2.2 and removed both installations. The MSI test also checked that a locked data file stopped removal. The [release workflow](https://github.com/nordandev/WindowCraft/actions/runs/51175271621) repeats these tests on the tag before publication. The Hyper-V tests used virtual graphics and storage. Physical USB writes, BIOS boot, physical GPUs and Narrator remain untested for 2.2.3.

## Earlier releases

Status as of 2026-12-19: 2.2.2 removes the startup animation and fixes problems found on Windows 11 Pro 26H2 build 26300.10251. See [the release notes](RELEASE-NOTES-2.2.2.md). The VM runs covered the affected tweaks, rollback, update modes and the CLI. Disk Cleanup and DISM finished without a click. Windows kept Edge and CoreAI installed, and restoring Widgets was partial. For the interface changes, 18 focused tests passed in the VM, with another seven checks for category order, switches and frame timing. A live check confirmed that moving the pointer across the startup dialog no longer darkens it on the software renderer. The software renderer benchmark ran at 100% and 150% scaling. The installers, USB export and physical GPUs were not tested for this version.

2.2.1 shows the closable Configuration Drift banner on Time Machine too, makes the Active mode on Windows Updates a green button the size of Apply, redraws the warning icon and insets card dividers 14 px on both sides, see `docs/RELEASE-NOTES-2.2.1.md`. Closing the banner also hides the sidebar count until the set of reset tweaks changes, and the drift list with a Re-apply button stays in Time Machine. `cargo test --release --locked` passed (674 tests, 42 ignored), and the changed views were checked in Iced renders on test data. No VM pass ran, nothing was tried by hand on a live system, and the high-contrast and light themes for the new Active button and the warning icon at 150% and 200% scaling were not checked.
2.2.0 adds a startup intro (with a switch in Settings), a floating sidebar that folds to a rail and holds the search, and a new look for the pages: each page in its own panel, animated check boxes and switches, and empty states with an icon, see `docs/RELEASE-NOTES-2.2.0.md`. The pages were checked from rendered screenshots in the dark and light themes, and the owner looked at the running app on the development PC. No VM pass ran, the install and the update to 2.2.0 were not tried, and the high-contrast theme, reduced motion and keyboard focus in the new sidebar were not checked by eye.
2.1.0 changes the controls (32 px buttons, chips and tabs, 48 px rows, a deeper fill on primary buttons), adds keyboard focus with Tab and Shift+Tab, lets the drift banner and notices be closed with an X, and fixes pages that opened scrolled down, see `docs/RELEASE-NOTES-2.1.0.md`. Every page was checked from screenshots on the development PC. The owner tested the install and the update to 2.1.0 by hand, and both worked. No scripted VM pass ran, the keyboard focus was not tried with Narrator, and the light and high-contrast themes were not checked by eye.
2.0.0 rebuilds ISO Studio as an offline image builder with its own ISO writer, see `docs/RELEASE-NOTES-2.0.0.md`. A Lite build ran in the Hyper-V VM, and its ISO booted with UEFI and Secure Boot and installed through OOBE to the desktop. Core and Custom builds, BIOS boot, USB media, updates and resume have not run yet.
1.7.0 checks GitHub for new versions (Settings, New versions: Off, Notify, Install) and can install them, see `docs/RELEASE-NOTES-1.7.0.md`. An actual update to a newer release and the Install mode have not run yet and need the VM.
1.6.0 adds link extensions (`ui.link`, run with
`--out <folder> -- <link>`), keeps an extension's `data` folder on update, and goes with YouTube
downloader 1.0.0 in WindowCraftExtensions, see `docs/RELEASE-NOTES-1.6.0.md`. The extension ran
outside the app; the flow in the app has not been clicked by hand and no VM pass ran yet.
1.5.2 fixes Security / Recommended after
Disable ALL Updates, marks Remove Microsoft Edge as irreversible and fixes the New Outlook
toggle, and adds the user guide in `docs/guide/`, see `docs/RELEASE-NOTES-1.5.2.md`. No VM pass
ran for 1.5.2. 1.5.1 adds a drop-down list for extensions
(`ui.choices`, passed as `--to <value>`) and lists the file converter as the second extension, see
`docs/RELEASE-NOTES-1.5.1.md`. The list was not clicked by hand and no VM pass ran for 1.5.1.
1.5.0 installs extensions
from github.com/nordandev/WindowCraftExtensions, the first one is the metadata stripper,
and the four built-in extensions of 1.2 to 1.4 are gone, see `docs/RELEASE-NOTES-1.5.0.md`. A
short VM pass (upgrade from 1.4.1, the Extensions page by mouse clicks, the folder lock, the
installers) passed; it found that metadata stripper 1.0.0 needed `VCRUNTIME140.dll`, fixed in
1.0.1. 1.4.1 was published from
github.com/nordandev/WindowCraft with x64 and ARM64 files matching `SHA256SUMS.txt`. It
fixes the option lists in the translated languages and seven bugs from a code review of 1.4.0,
and moves the credit to WindowCraft Dev Team, see `docs/RELEASE-NOTES-1.4.1.md`. A short VM
pass (upgrade, uninstall, WCLANGUAGE, the fixes in Polish) passed 76 of 76. 1.4.0 was
published with x64 and ARM64 files matching `SHA256SUMS.txt`. It
translates the catalog into the seven other interface languages and closes the rest of the
1.3.0 audit (E10, E11, D1 to D12, offline t14), see `docs/RELEASE-NOTES-1.4.0.md`. 1.3.1
fixed what a full audit of 1.3.0 found in the engine, ISO Studio, the interface, profiles and
translations, see `docs/RELEASE-NOTES-1.3.1.md`. 1.3.0 was published with x64 and ARM64 files matching
`SHA256SUMS.txt`, and added the introduction on the first start and the page tips, see
`docs/RELEASE-NOTES-1.3.0.md`. 1.2.1 fixed what the full VM test of 1.2.0 found. 1.2.0 added the Extensions page (metadata stripper, file converter, ffmpeg, YouTube downloader),
see `docs/RELEASE-NOTES-1.2.0.md`. 1.0.3 fixed the Control Panel applet buttons, KB-9
and KB-10. 1.0.2 moved drawing to the GPU through wgpu (Direct3D 12) with tiny-skia as the
fallback. 1.0.2-rc1 was a pre-release of the same version on the CPU renderer alone. 0.1.0 and
1.0.0 were pre-releases.

The system-changing features ran for the first time on a live system on 2026-11-04: Windows 11
Home 26H2, build 26300, Polish, in VirtualBox 7.2.22, driven by `crates/windowcraft-app/tests/live_vm.rs`
and a PowerShell script in `target/vm/` (not in the repository). The results are in
`docs/RELEASE-NOTES-1.0.1.md`. Section 4 lists what is still open.

The language checks used a Polish Windows installation. The eight languages on English Windows and the installer in every language still need separate checks.

## 1. Repository

- [x] Add `.mcp.json` and `tools/` to `.gitignore`. They are local development tooling, and
      `.mcp.json` contains a local path.
- [x] Use the GitHub `noreply` commit email, which keeps a personal one private.
- [x] Create the repository at <https://github.com/nordandev/WindowCraft>.
- [x] Run `git init` on branch `main` and make the first commit.
- [x] Push `main` to GitHub.
- [x] Check that the name WindowCraft is free on GitHub, winget and in the Microsoft Store.
- [x] Set the repository URL in `Cargo.toml`, `packaging/build.ps1`, the README and the
      installers. It leads nowhere until the repository exists.
- [x] Add `description` and `authors` to `[workspace.package]` in `Cargo.toml`.
- [x] Add screenshots to the README. The `render_readme_screens` test writes eight views to `docs/screenshots/` with sample data. The Inspector page can show hardware identifiers, so it stays out of the public set.
- [x] Add `SECURITY.md` with a private way to report a vulnerability. This tool runs elevated.
- [x] Add `CONTRIBUTING.md` and issue templates that ask for the output of `--export-report`.
- [x] Date the 0.1.0 entry in `CHANGELOG.md`.

## 2. Legal

- [x] **Add third-party notices.** `NOTICE.md` covers only WinUtil, but the binary statically
      links about 230 crates. Their licenses include MIT, Apache-2.0, BSD-2-Clause,
      BSD-3-Clause, ISC, Unicode-3.0, Zlib and BSL-1.0, and most require the notice to ship with
      the binary. Generated by `packaging/make-notices.mjs` into `THIRD-PARTY-NOTICES.md`, which
      the MSI installs and `dist/` carries as a release file.
- [x] Set the copyright holder to Nordan in `LICENSE`, the installers and the exe version data (WindowCraft Dev Team until 1.4.1).
- [x] Confirm the rights to the logo in `crates/windowcraft-app/assets/logo-source.jpg`.
- [x] Confirm where the path data in `crates/windowcraft-app/src/icons.rs` comes from. The paths
      were written in the first development session to a "Lucide style" brief. Most coordinates
      differ from Lucide, but the wrench starts at Lucide's `M14.7 6.3` and the eye follows
      Feather's construction, so `NOTICE.md` carries the Lucide ISC and Feather MIT notices.
- [x] Reword "A native successor to Chris Titus Tech's WinUtil" in the README and add a clear
      "not affiliated" line. The WinUtil credit in `NOTICE.md` stays.

## 3. Build and CI

Check the commit and the tag separately. The Release workflow runs CI again before it publishes the tested packages.

- [x] Run `ci.yml` on GitHub. The runners are elevated Windows Server 2025 machines. All tests pass
      there, and the `wimgapi` test ran its capture, export and split for the first time.
- [ ] Confirm no test changes the runner when it runs elevated. Every local run so far was
      unelevated.
- [x] Run `release.yml` with tag `v0.1.0`. Confirm clang is on PATH for ARM64, that both
      architectures build, and that the release gets all 6 files plus `SHA256SUMS.txt` and `THIRD-PARTY-NOTICES.md`.
- [x] Pin the toolchain with `rust-toolchain.toml`, because `dtolnay/rust-toolchain@stable` moves.
- [x] Pin GitHub Actions to commit hashes. They use moving tags such as `@v4`.
- [x] Add an ARM64 compile to `ci.yml`, so it does not break between releases.
- [x] Set `rust-version` correctly. It says 1.85, but `cast_unsigned` in
      `crates/windowcraft-engine/src/dism.rs` needs 1.87 or later. It is now set to 1.99.

## 4. Testing

### Real system changes

- [x] **Work through `docs/VM-TEST-PLAN.md` in a disposable VM.** Done on 2026-11-04 in VirtualBox:
      tweaks and rollback, drift, services, AppX removal, DISM features, update modes, BitLocker,
      an ISO build, a USB write, and a Windows install from that USB media on a VM with no TPM,
      through OOBE and the first logon. Found and fixed: CscService on Home, RAM 0 in VMs, dark
      mode ignored by 26H2, the DVD_ROM label.
- [x] Install an ISO with Dark mode by default. Check the first account and Explorer after restarting Windows.
- [ ] Install an ISO with the release executable and an app profile. Check the first sign-in and confirm that Setup removes the temporary profile and executable.
- [x] Add these to the VM plan, which does not cover them yet: uninstall, `--purge-data`, the
      first-logon cleanup and the MSI upgrade below.
- [x] Fix the plan's exit code steps, which KB-2 affects.

### Installers

- [x] Run `packaging/verify-install.ps1` on the final packages, with no WindowCraft installed.
      1.0.0, files downloaded from the release and checked against `SHA256SUMS.txt`: 104 of 104
      checks over 2 rounds of MSI, MSI with `WCLANGUAGE=pl`, and `setup.exe`, on 2026-11-04.
- [x] Upgrade with `setup.exe` from 0.1.0 to 1.0.0 on the development machine, over an install in
      real use: exit 0, both uninstall entries moved to 1.0.0, the two data files were byte for
      byte the same afterwards, and 1.0.0 opened the 0.1.0 history (`--export-report` exit 0).
- [x] **Upgrade with the MSI alone.** In the VM, 0.1.0 to 1.0.0 and 1.0.0 to 1.0.1: exit 0, the
      history byte for byte the same, one uninstall entry with the new version, and the new
      version opened the old history.
- [ ] Interactive `setup.exe`: logo, license page, install, launch, uninstall from Settings.
- [ ] Time the first launch from the Start menu and check the Windows Installer events. The shortcut has been a plain .lnk file since 1.1.0.
- [ ] Interactive MSI: banner and panel images, license page, the "Launch WindowCraft" checkbox.
- [x] Settings shows exactly one WindowCraft entry after `setup.exe`. Of the two uninstall keys,
      the MSI one has `SystemComponent=1`, so only the `setup.exe` entry is listed (1.0.0).
- [ ] Uninstall with two user profiles: data must go from both. Only one was tested.
- [x] Uninstall while WindowCraft is running. In 1.0.2 the window kept running (KB-9); WiX
      `CloseApplication` did not reach it from the quiet uninstall. 1.0.3 runs
      `windowcraft.exe --close-running` as SYSTEM before it removes files. In the VM the MSI and
      `setup.exe` uninstall closed the window, exit 0, nothing left.
- [ ] Uninstall from Settings with the full MSI interface while WindowCraft is open. Windows may
      show its "files in use" dialog before the close step runs.
- [ ] Junction safety when elevated. It passed unelevated, and uninstall runs as SYSTEM.
- [ ] Clean Windows 11 install with no Visual C++ runtime.
- [ ] Oldest supported Windows 11, build 22000, and the refusal on Windows 10.

### ARM64

- [ ] Check the interface on an ARM64 PC. The Windows ARM64 runner tests the portable executable, MSI and Setup without a desktop session.
- [ ] Confirm the uninstall cleanup there. The custom action DLL is x86 and runs under emulation.
- [ ] Confirm that ISO Studio builds an ARM64 image on ARM64 (DISM API, `dism.exe`, the UEFI-only
      boot record).

### Interface

- [x] Esc clears a focused search on the first press. Checked with keyboard input in WCTest for 2.2.4.
- [ ] Mica, the sidebar and animations on the tiny-skia path by hand. In the 1.0.2 VM run the CPU
      path drew every page and scrolled; Mica itself was not judged by eye.
- [x] GPU path on a GeForce RTX 2060 at 2560 by 1440 and 164 Hz: 152 scroll frames 6.07 ms apart
      (median), slowest 6.85 ms, 113 MB working set.
- [ ] GPU path on Intel and AMD graphics, and on a laptop that switches between two GPUs.
- [ ] The Autoruns and DNS pages in the app. The engine behind them was verified live.
- [ ] 100%, 150% and 200% scaling, plus a small window at the 980 by 600 minimum.
- [ ] Light mode, dark mode, high contrast, and transparency turned off.
- [ ] An English Windows. All development happened on a Polish one.
- [ ] Check the full application with a keyboard and Narrator. Verify page tips on first launch, dismissal with Escape, Reset in Settings and persistence after a restart in all eight languages.

### Trust

- [x] Upload the release files to VirusTotal (submitted by release URL on 2026-11-04). Both
      `setup.exe` files: 0 detections (0/71 x64, 0/70 ARM64). Both MSIs: 1/62, SentinelOne
      "Static AI - Suspicious MSI". x64 portable, which is the same `windowcraft.exe` the
      installers put in Program Files: 2/71, Microsoft `Trojan:Win32/Wacatac.C!ml` and
      SentinelOne "Static AI - Suspicious PE". ARM64 portable: 1/69, SentinelOne only. Defender
      on the development machine, real-time on with signatures 1.463.125.0, reported nothing.
- [ ] **Report the Microsoft detection as a false positive** at
      <https://www.microsoft.com/en-us/wdsi/filesubmission> (Software developer, file
      `WindowCraft-1.0.0-x64-portable.exe`, SHA-256 `02360d8f...f81`). `!ml` is a machine
      learning verdict, and Defender ships with every Windows, so a user's copy could be
      quarantined. Needs the owner's Microsoft account.
- [x] Decide on code signing. Decided on 2026-11-09: no code signing for now. SmartScreen warns
      every user and the README says so; signed binaries would draw fewer machine learning
      verdicts like the one above.

## 5. Known bugs

### Fixed

| ID | Bug | Resolution |
| :--- | :--- | :--- |
| KB-1 | Closing the window during a job gives no warning. The app exits and the job stops partway. Child tools such as winget or DISM probably run on. | Closing the window during a job asks for confirmation. Quitting anyway cancels the job. |
| KB-2 | The exe is a GUI binary, so cmd and PowerShell do not wait for exit codes. Scripted deployments are affected. | Installers add `windowcraft-cli.exe` next to `windowcraft.exe`. It waits and returns the exit code. The portable build uses `Start-Process -Wait` or `\| Out-Null`. |
| KB-3 | Rolling back a session counted native steps as undone without doing anything. Features recorded no native steps at all. | Features record their native steps. A rollback lists what it could not undo, and the session shows "Partly rolled back". |
| KB-4 | The `AutoRegBackup` task and OpenSSH firewall rule could not be removed from inside the app. | Rolling back `reg-backup` deletes `AutoRegBackup` task. Rolling back OpenSSH Server removes its firewall rule. The firewall rule survives uninstall on purpose. |
| KB-5 | Clearing "ISO Studio work files" while an ISO session was open broke the next build. | 1.0.0: the cleaner skips them while an ISO is open or an image is mounted in `iso\mount`. |
| KB-6 | Any unclassified snapshot database error counted as corruption. | 1.0.0: only `StorageError::Corrupted` and an `InvalidData` header move the file aside. `UpgradeRequired` and other errors leave it and report. |
| KB-7 | Unknown fields on `NativeOp` variants without parameters were accepted. | 1.0.0: `native_ops_carry_no_unknown_fields` round-trips every operation in the catalogs. |
| KB-8 | Enabled DISM features stayed enabled after a rollback. | 1.0.0: feature steps record `was_on` from `DismGetFeatureInfo`, and a rollback disables only those that were off. Sessions from 0.1.0 still roll back partly. |
| SEC-1 | The CTT PowerShell profile came from a moving `main` branch. | 1.0.0: pinned to commit `daa7ba2` with SHA-256. 1.1.0: replaced by a profile built into WindowCraft, so nothing is downloaded. |
| SEC-2 | The Adobe block list came from a moving branch. | 1.0.0: pinned to commit `3512d92` with SHA-256, and validation rejects unpinned lists. |
| KB-9 | Uninstalling while WindowCraft was open left the window running. | 1.0.3: the uninstaller runs `windowcraft.exe --close-running` as SYSTEM before it removes files. Checked in the VM for the MSI and `setup.exe`. |
| KB-10 | `setup.exe` of 1.0.2 over `setup.exe` of 1.0.2-rc1 left two "WindowCraft 1.0.2" entries in Installed apps. | 1.0.3: `setup.exe` of a higher version replaces both. Checked in the VM. |
| KB-11 | The ten `.cpl` buttons on the System page failed with "ShellExecuteW failed" and 0x0000001F, because `cplfile` has no `open` verb. | 1.0.3: applets open through `control.exe`, other targets with their default verb. |
| KB-12 | The Start menu offered no way to uninstall WindowCraft. Its advertised shortcut belonged to the MSI, which `setup.exe` hides. | 1.1.0: plain shortcut, and the `setup.exe` entry has an `InstallLocation`. |
| KB-13 | The hover and press highlight of the first and last row in a group had square corners over the rounded border. | 1.1.0: those rows take the corner radius of the group. |
| KB-14 | Installing the PowerShell profile twice replaced the backup of the user's own profile, so removing it could not restore that profile. | 1.1.0: a second install keeps the first backup; removing leaves a profile the user wrote later alone. |
| KB-15 | Rolling back the telemetry tweak left `AllowTelemetry=0`: the value was the DiagTrack copy under `CurrentVersion\Policies\DataCollection`, which DiagTrack writes back after a delete. | 1.1.0: the tweak writes the Group Policy value. Sessions from 1.0.3 and earlier still roll back the old copy. |
| KB-16 | Rolling back "Turn off hibernation" failed where the firmware has no S4, because `powercfg /hibernate on` errors. | 1.1.0: turning hibernation on is skipped without S4. |

### Open

| ID | Severity | Issue | Workaround |
| :--- | :--- | :--- | :--- |
| SEC-3 | Low | `OOSU10.exe` and `Autologon.exe` have no pinned hash, because the vendors serve them from fixed "latest" URLs. Authenticode verifies the publisher signature. | None needed. |

## 6. Known limitations

These are intended for the release notes.

- WindowCraft runs on Windows 11 x64 and ARM64. The interface and tweak descriptions have eight languages. Package IDs, command output and some error details stay in English.
- The builds are not code-signed, so SmartScreen shows a warning on first run.
- Uninstalling deletes Time Machine history for every user. Roll changes back first if you want them undone. If a data file is locked, unlock it and retry. The MSI recovery option `WCSKIPCLEANUP=1` skips cleanup when the executable cannot run. See the [removal instructions](../README.md#update-or-uninstall).
- Uninstalling does not undo settings you changed. That covers tweaks, removed apps, installed
  packages including Chocolatey, OpenSSH Server with its firewall rule, restore points and
  backups kept beside system files, such as `hosts.bak`.
- The portable build has no uninstaller. Run `windowcraft.exe --purge-data` from an elevated
  terminal, then delete the file.
  Without elevation it removes only your own data folder.
- The portable build does not contain `windowcraft-cli.exe`. In PowerShell, run
  `Start-Process -Wait .\windowcraft.exe -ArgumentList "..."` or pipe to `Out-Null` to wait for completion.
- Time Machine cannot restore removed packages, uninstalled apps or BitLocker decryption.
- Rolling back OpenSSH Server removes its firewall rule, while the server and its services stay
  installed. The firewall rule survives uninstall on purpose.
- If you elevate with a different administrator account, per-user tweaks go to that account, and
  it has its own separate Time Machine history.
- Commands that use Time Machine, such as `--run` and `--check-drift`, fail while the app is open,
  because only one process can hold the snapshot database.
- ISO Studio checks for space on the NTFS work volume and at the output path. Allow extra space for image servicing. Core turns off Windows Update and Defender. Use it only in a VM.
- Microsoft can block the ISO download from some networks with code `715-123130`. A direct link
  or a local ISO works then.
- The DNS benchmark needs HTTP/2, because Quad9's DoH endpoint does not answer over HTTP/1.1.

## 7. Optional size work

- Replace the SVG icons to drop `resvg`, `usvg` and about 25 other crates. This saves about 1 MB
  and needs a visual check.
- Reduce the `windowcraft.ico` 256 px frame, currently about 130 KB.
- Minify the embedded catalogs, which saves about 33 KB.

## 8. Already verified

These do not need repeating unless the code changes.

| Area | Result |
| :--- | :--- |
| Unit and integration tests | 650 pass in 2.0.0 (564 in 1.6.0, 558 in 1.5.2 and 1.5.1, 554 in 1.5.0, 538 in 1.3.0, 511 in 1.2.1, 504 in 1.2.0, 449 in 1.1.0, 432 in 1.0.3, 407 in 1.0.0), 4 network tests are opt-in and pass (pinned downloads, TLS, DNS benchmark), clippy clean with `-D warnings` |
| GitHub CI | Passes on an elevated Windows Server 2025 runner, including the ARM64 compile |
| Lockfile | `cargo check --locked` passes |
| Console program | `windowcraft-cli` waits, passes output through, returns exit codes, and reports a missing `windowcraft.exe` |
| Install and uninstall, x64 | Final packages: 2 rounds each of MSI and `setup.exe`, 66 of 66 checks, nothing left behind, including data folder, Package Cache, `%TEMP%`, PATH, services and tasks. An install in real use also uninstalled cleanly. |
| Background activity | WindowCraft runs without a service. By default it checks GitHub at startup. Installed copies also check daily. Drift checks are optional and share the scheduled task with the update check. |
| Memory and startup | 26 MB against a 30 MB budget. Titled window in 62 to 89 ms over 6 runs, against a 50 ms budget, so startup misses it. |
| Autoruns | No Windows binary is reported as unsigned |
| DNS benchmark | All 8 providers answer over UDP, TCP and DoH |
| Catalog counts | The numbers in `CHANGELOG.md` match the data |
| Code quality | No `TODO` or `FIXME`, and no `unwrap` in shipped code paths |

`packaging/verify-install.ps1` must start from a normal elevated PowerShell. A shell started by a
packaged app sees a virtualized `%LOCALAPPDATA%`, which makes the data folder checks fail falsely.

## 9. Release steps

1. Set `version` in `Cargo.toml`, write `docs/RELEASE-NOTES-<version>.md`, date the
   `CHANGELOG.md` entry and push `main`.
2. Check the CI summary and the light and dark renders in the `screenshots` artifact.
   The Windows jobs test the sandbox, capture a small WIM and check Portable, MSI and Setup
   on x64 and ARM64. Each installer upgrades the highest earlier stable release.
3. Finish section 4 in WCTest before a stable release. Keep real system changes, UAC, WinGet,
   DPI, GPU and animation checks there. Test full ISO servicing, boot and installation in a VM.
   Physical USB writes need a separate machine with access to the device.
4. After approval, push `v<version>` for a stable release or add a suffix for a pre-release.
   The Release workflow runs CI on the tag. It publishes only the tested packages with the
   notes from `docs/RELEASE-NOTES-<version>.md`. Include the suffix in the notes filename.
5. Download the files on a clean machine, check `SHA256SUMS.txt`, install and uninstall.

To make a pre-release stable without changes, edit its GitHub release: clear "Set as a
pre-release", set it as the latest release and drop the suffix from the title. Do not rebuild the
same version under a new tag. The MSI replaces a build of the same version
(`AllowSameVersionUpgrades`), but the WiX 3 bootstrapper does not: in the VM a second
`setup.exe` build of 1.0.2 over the first left two "WindowCraft 1.0.2" entries in Installed apps,
one of them a stale bundle. A stable release with code changes gets the next version number.
