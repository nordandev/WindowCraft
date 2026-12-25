<p align="center">
  <img src="crates/windowcraft-app/assets/logo-256.png" alt="WindowCraft logo" width="128">
</p>

<h1 align="center">WindowCraft</h1>

<p align="center">
  A native Windows 11 tool written in Rust for x64 and ARM64. Install apps, remove preinstalled packages, change Windows settings and build installation media. Time Machine records changes that you can undo.
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-b7410e?style=flat-square&logo=rust&logoColor=white">
  <img alt="Windows 11 x64 | ARM64" src="https://img.shields.io/badge/Windows%2011-x64%20%7C%20ARM64-2f7bf5?style=flat-square">
  <img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-3a3a3a?style=flat-square">
  <a href="https://github.com/nordandev/WindowCraft/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/nordandev/WindowCraft?style=flat-square"></a>
</p>

<p align="center">
  <a href="https://windowcraft.dev"><b>windowcraft.dev</b></a> ·
  <a href="https://github.com/nordandev/WindowCraft/releases/latest">Download</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="#what-it-does">What it does</a> ·
  <a href="#install">Install</a> ·
  <a href="#privacy">Privacy</a> ·
  <a href="#build-and-test">Build and test</a> ·
  <a href="#support">Support</a> ·
  <a href="#license">License</a>
</p>

<p align="center">
  <img src="docs/screenshots/tweaks.png" alt="X-Ray Inspector showing the registry values and service behind Limit Windows telemetry" width="100%">
  <br>
  <sub>In Tweaks &amp; Privacy, use the eye icon to check which settings already match.</sub>
</p>

<table>
  <tr>
    <td width="25%" valign="top">
      <h3>Changes you can roll back</h3>
      Time Machine saves previous settings for tweaks, optional Windows components and update modes. You can roll back a session or restore one value.
    </td>
    <td width="25%" valign="top">
      <h3>The X-Ray Inspector</h3>
      Check which registry values and services a tweak uses. Compare the current value with the requested one. Undo needs a saved snapshot.
    </td>
    <td width="25%" valign="top">
      <h3>No telemetry</h3>
      WindowCraft collects no telemetry and runs no background service. By default, it checks GitHub for new releases at startup. Installed copies also check once a day. You can turn off automatic checks in Settings under New versions.
    </td>
    <td width="25%" valign="top">
      <h3>ISO Studio</h3>
      Open a local Windows 11 ISO or download one from Microsoft. Choose Lite, Core or Custom, review the 56 groups and add updates or drivers. Save a recipe, build a bootable ISO or write to a USB drive.
    </td>
  </tr>
</table>

## What it does

WindowCraft has nine pages in one window. The [user guide](docs/guide/README.md) covers each page and the command line. You can also read it on [windowcraft.dev](https://windowcraft.dev/docs/).

If you close WindowCraft with pending selections, it shows how many tweaks, apps, AppX packages and optional features are still queued. Press Esc to return to the app. Completed items leave the queue, so you can retry failed installations without picking the apps again.

When you [import a WinUtil profile](docs/guide/tweaks.md#profiles), WindowCraft lists the settings and apps it skipped. Check the remaining selections before you run them.

If you apply a tweak twice, roll back the latest session to keep the first change. Rolling back the earlier session also undoes later changes to that tweak. [Time Machine](docs/guide/time-machine.md#roll-back) leaves other tweaks in the later sessions alone.

DNS changes, app installs and removals from the AppX tab have no Time Machine session. Write down any custom DNS addresses before you change them.

<details>
  <summary>What happens if I close the window with pending selections?</summary>
  <p>Stay in WindowCraft keeps the selections. Discard and quit closes the window without running them.</p>
  <img src="docs/screenshots/pending.png" alt="The close dialog shows one pending tweak and three selected applications" width="100%">
</details>

| Page | What it covers |
| :--- | :--- |
| [Applications](docs/guide/applications.md) | 239 apps in 10 categories. WinGet has IDs for all 239 and Chocolatey for 220 |
| Tweaks &amp; Privacy | 73 controls, 33 removable AppX packages and three presets. Minimal queues up to 6 tweaks, Standard up to 14 and Advanced up to 22 |
| System Config &amp; Fixes | 32 entries for optional Windows components, repairs, Control Panel applets, a PowerShell profile and OpenSSH Server |
| Windows Updates | Default, Security / Recommended, Stay on this Windows version (security updates) and Disable ALL Updates |
| ISO Studio | Offline image builder (Lite, Core, Custom), Microsoft download, updates, recipes, native ISO writer and USB export |
| Time Machine | Every session with its changes, rollback of a session or of one change, drift detection |
| System &amp; Gaming Inspector | MSI interrupt mode, display timers, autoruns, a cache cleaner and a DNS benchmark over UDP, TCP and DoH |
| Extensions | Optional extensions from the WindowCraftExtensions repository (a metadata stripper, a file converter and a YouTube downloader), none installed by default |
| Settings | Eight interface languages, the theme, an optional scheduled drift check, the first-start questions and page tips, WindowCraft update checks, support and website links |

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/applications.png" alt="7-Zip, AutoHotkey and Bitwarden selected in the Utilities category with WinGet" width="100%">
      <br>
      <sub>Choose a package manager and check the package ID before installing an app.</sub>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/system.png" alt="The System Config and Fixes page with system tools and fixes" width="100%">
      <br>
      <sub>Install optional Windows components or run a repair.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/extensions.png" alt="The Extensions page with the Available extensions group and Metadata stripper" width="100%">
      <br>
      <sub>Install individual tools from the WindowCraftExtensions repository.</sub>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/settings.png" alt="The Settings page with language, theme, the automatic drift check and the About group" width="100%">
      <br>
      <sub>Choose a language and theme or schedule checks for reverted tweaks.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/iso.png" alt="ISO Studio with a Windows 11 source and the edition picker" width="100%">
      <br>
      <sub>Choose a Windows edition before you build an ISO or prepare a USB drive.</sub>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/first-start.png" alt="The plan suggested after four questions on first launch" width="100%">
      <br>
      <sub>Four questions suggest a preset on first launch. You decide when to run it.</sub>
    </td>
  </tr>
</table>

## Install

WindowCraft runs on Windows 11 (build 22000 or later). Download the [latest release](https://github.com/nordandev/WindowCraft/releases/latest).

[Version 2.2.6](docs/RELEASE-NOTES-2.2.6.md) speeds up search, scrolling and rollback. The [performance comparison with 2.2.5](docs/PERFORMANCE-2.2.6.md) covers all nine pages, startup and background work.

| File | Use it when |
| :--- | :--- |
| `WindowCraft-<version>-<arch>-setup.exe` | You want a normal installation with a Start menu entry. |
| `WindowCraft-<version>-<arch>.msi` | You deploy with Intune, GPO or `msiexec /qn`. |
| `WindowCraft-<version>-<arch>-portable.exe` | You want to run it without installing. |

Checksums are in `SHA256SUMS.txt`. The builds are unsigned, so SmartScreen may warn on the first run. Every preset starts with a restore point. If Windows cannot create one, the preset stops.

An administrator can preset the interface language for every user with `WCLANGUAGE` (`en`, `pl`, `de`, `fr`, `es`, `it`, `pt-BR` or `uk`). A user's own choice in the app wins.

```powershell
msiexec /i WindowCraft-2.2.6-x64.msi WCLANGUAGE=pl /qn
```

## Update or uninstall

Run a newer Setup or MSI to update WindowCraft and keep your history. To remove an installed copy, open Installed apps in Windows Settings. Uninstalling removes WindowCraft data for every user. Changes you made to Windows stay in place. Before you uninstall, use Time Machine to restore any saved settings you want back. Restore custom DNS addresses separately in Windows Settings.

If removal fails because a file is in use, close the program that holds it and try again. If the cleanup program cannot run, an administrator can use `WCSKIPCLEANUP=1` with `msiexec /x` as a last resort. This skips process shutdown and data removal. Close WindowCraft first and use a working portable copy to clean up afterwards.

For a portable copy, run `.\WindowCraft-2.2.6-x64-portable.exe --purge-data` from an elevated PowerShell window in the download folder, then delete the executable. Use the ARM64 filename if you downloaded that build. Without elevation the command removes only your own data.

## Privacy

WindowCraft collects no telemetry. By default it asks GitHub for the latest release at startup. An installed copy also checks once a day through Task Scheduler. GitHub receives the app version and your IP address. Under New versions in Settings, choose Off to stop automatic checks, Notify for a notice or Install to let an installed copy download, verify and run Setup.

Other network requests follow actions you start. Package managers, Microsoft downloads, extensions, external tools and DNS tests contact their respective providers.

## Build and test

You need the Rust toolchain from `rust-toolchain.toml`, the MSVC build tools and the Windows SDK.

```bash
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --release --locked --workspace
cargo build --release --locked
```

`./packaging/build.ps1` writes installers to `dist/`. Add `-Architecture arm64` for ARM64. Use a disposable VM for [tests that change live settings](docs/VM-TEST-PLAN.md). See [CONTRIBUTING.md](CONTRIBUTING.md) for pull requests.

## Support

See [Accessibility](ACCESSIBILITY.md) for keyboard shortcuts and known limitations.

Write to <support@windowcraft.dev> or open an issue on [GitHub Issues](https://github.com/nordandev/WindowCraft/issues). Security reports go through [SECURITY.md](SECURITY.md).

## License

WindowCraft is under the MIT License, see [LICENSE](LICENSE). [NOTICE.md](NOTICE.md) lists the third-party material in the repository and the installers, and [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) the licenses of the Rust crates.
