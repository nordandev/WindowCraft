<!-- Made by Nordan -->
<p align="center">
  <img src="crates/windowcraft-app/assets/logo-256.png" alt="WindowCraft logo" width="128">
</p>

<h1 align="center">WindowCraft</h1>

<p align="center">
  A native Windows 11 tool written in Rust (x64 and ARM64) for installing apps, removing bloat, applying privacy and performance tweaks, building custom installation media. Changes can be rolled back.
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
  <a href="docs/RELEASE-NOTES-2.2.2.md">Release notes</a> ·
  <a href="#what-it-does">What it does</a> ·
  <a href="#install">Install</a> ·
  <a href="#privacy">Privacy</a> ·
  <a href="#build-and-test">Build and test</a> ·
  <a href="#support">Support</a> ·
  <a href="#license">License</a>
</p>

<p align="center">
  <img src="docs/screenshots/tweaks.png" alt="WindowCraft on the Tweaks and Privacy page with the X-Ray Inspector open on Turn off Windows telemetry" width="100%">
  <br>
  <sub>Tweaks &amp; Privacy with the X-Ray Inspector open on Turn off Windows telemetry.</sub>
</p>

<table>
  <tr>
    <td width="25%" valign="top">
      <h3>Changes you can roll back</h3>
      Before every change WindowCraft saves the previous value. Time Machine keeps each run as a session, and a rollback undoes the whole session or one change. Removed packages, uninstalled apps and BitLocker decryption cannot be undone, and WindowCraft asks before them.
    </td>
    <td width="25%" valign="top">
      <h3>The X-Ray Inspector</h3>
      For any tweak it lists each registry value and service it touches, with the current value, the target and the value a rollback writes back. You see it before anything runs.
    </td>
    <td width="25%" valign="top">
      <h3>No telemetry</h3>
      A native program written in Rust, with no PowerShell scripts behind it. It collects no telemetry and runs no background service or tray icon. By default, it checks GitHub for new releases at startup. Installed copies also check once a day. You can turn off automatic checks in Settings → New versions.
    </td>
    <td width="25%" valign="top">
      <h3>ISO Studio</h3>
      Open a local Windows 11 ISO or download one from microsoft.com, edit the image offline in Lite, Core or Custom mode across 57 removal groups, slipstream updates, save portable recipes and write a bootable ISO or USB drive with WindowCraft's own writer.
    </td>
  </tr>
</table>

## What it does

WindowCraft has nine pages in one window, plus `windowcraft-cli.exe` for automated runs. The full guide is in [docs/guide](docs/guide/README.md) and on [windowcraft.dev/docs](https://windowcraft.dev/docs/).

| Page | What it covers |
| :--- | :--- |
| Applications | 239 apps across 10 categories through WinGet or Chocolatey |
| Tweaks &amp; Privacy | 76 tweaks, 34 removable AppX packages and the presets Minimal (6), Standard (14) and Advanced (22) |
| System Config &amp; Fixes | 33 optional features and one-click repairs, Control Panel applets, a PowerShell profile and OpenSSH Server |
| Windows Updates | Default, Security / Recommended, Stay on this Windows version and Disable ALL Updates |
| ISO Studio | Offline image builder (Lite, Core, Custom), Microsoft download, updates, recipes, native ISO writer and USB export |
| Time Machine | Every session with its changes, rollback of a session or of one change, drift detection |
| System &amp; Gaming Inspector | MSI interrupt mode, display timers, autoruns, a cache cleaner and a DNS benchmark over UDP, TCP and DoH |
| Extensions | Optional extensions from the WindowCraftExtensions repository (a metadata stripper, a file converter and a YouTube downloader), none installed by default |
| Settings | Eight interface languages, the theme, an optional scheduled drift check, the first-start questions and page tips, WindowCraft update checks, support and website links |

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/applications.png" alt="The Applications page with the Browsers category and the WinGet source selected" width="100%">
      <br>
      <sub>Applications: 239 apps in 10 categories through WinGet or Chocolatey.</sub>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/system.png" alt="The System Config and Fixes page with system tools and fixes" width="100%">
      <br>
      <sub>System Config &amp; Fixes: optional Windows features and one-click repairs.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/extensions.png" alt="The Extensions page with the Available extensions group and Metadata stripper" width="100%">
      <br>
      <sub>Extensions: separate programs from the WindowCraftExtensions repository, installed only when you pick one.</sub>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/settings.png" alt="The Settings page with language, theme, the automatic drift check and the About group" width="100%">
      <br>
      <sub>Settings: language, theme, the drift check and WindowCraft update checks.</sub>
    </td>
  </tr>
  <tr>
    <td colspan="2" align="center" valign="top">
      <img src="docs/screenshots/first-start.png" alt="The first-start question screen with four numbered answers" width="50%">
      <br>
      <sub>First start: four questions pick a preset. Nothing changes until you run it.</sub>
    </td>
  </tr>
</table>

## Install

WindowCraft runs on Windows 11 (build 22000 or later). The newest published build is on the [Releases page](https://github.com/nordandev/WindowCraft/releases/latest). The source in this repository is version 2.2.2, and [docs/RELEASE-NOTES-2.2.2.md](docs/RELEASE-NOTES-2.2.2.md) lists what changed in it.

| File | Use it when |
| :--- | :--- |
| `WindowCraft-<version>-<arch>-setup.exe` | You want a normal installation with a Start menu entry. |
| `WindowCraft-<version>-<arch>.msi` | You deploy with Intune, GPO or `msiexec /qn`. |
| `WindowCraft-<version>-<arch>-portable.exe` | You want to run it without installing. |

Checksums are in `SHA256SUMS.txt`. The builds are not code-signed, so SmartScreen warns on the first run. Create a restore point before you apply changes; every preset starts with one.

An administrator can preset the interface language for every user with `WCLANGUAGE` (`en`, `pl`, `de`, `fr`, `es`, `it`, `pt-BR` or `uk`). A user's own choice in the app wins.

```powershell
msiexec /i WindowCraft-2.2.2-x64.msi WCLANGUAGE=pl /qn
```

## Privacy

WindowCraft has no telemetry. By default it asks GitHub for its newest release at each start, and the installed copy also asks once a day from Task Scheduler. The request carries the app version and nothing about the computer. Settings, New versions, turns the check off (Off), leaves it at a notice (Notify) or lets the installed copy download, verify and run the new setup by itself (Install).

Everything else connects only when a user starts it: WinGet or Chocolatey packages, Windows ISO and tool downloads, the extension list and extensions from GitHub, and the DNS benchmark. Those services have their own privacy policies.

## Build and test

You need the Rust toolchain from `rust-toolchain.toml`, the MSVC build tools and the Windows SDK.

```bash
cargo build --release -p windowcraft-app
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`./packaging/build.ps1` builds the installers into `dist/`; add `-Architecture arm64` for ARM64. Tests never change live settings. Tests that change a real system run only in a VM, see [docs/VM-TEST-PLAN.md](docs/VM-TEST-PLAN.md). [CONTRIBUTING.md](CONTRIBUTING.md) has the rules for pull requests.

## Support

See [Accessibility](ACCESSIBILITY.md) for keyboard shortcuts and known limitations.

Write to <support@windowcraft.dev> or open an issue on [GitHub Issues](https://github.com/nordandev/WindowCraft/issues). Security reports go through [SECURITY.md](SECURITY.md).

## License

WindowCraft is under the MIT License, see [LICENSE](LICENSE). [NOTICE.md](NOTICE.md) lists the third-party material in the repository and the installers, and [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) the licenses of the Rust crates.

Made by Nordan.
