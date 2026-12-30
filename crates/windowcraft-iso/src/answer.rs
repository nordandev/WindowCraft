// Made by Nordan
//! `autounattend.xml`, `ei.cfg` and first-boot provisioning generation.

use serde::{Deserialize, Serialize};
use windowcraft_engine::updates::{AU_POLICY, OOBE_PAUSE_MARKER, SETUP_KEY};

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerOptions {
    /// Image index pinned in `/IMAGE/INDEX`. Single-edition exports always use 1.
    pub image_index: u32,
    /// `Professional`, `Core` and so on, as written to `ei.cfg`.
    pub edition_id: String,
    pub architecture: String,
    pub local_account: bool,
    pub dark_mode: bool,
    /// Pause updates temporarily. SetupComplete or first logon lifts the pause.
    pub pause_updates_during_oobe: bool,
    /// Writes `<Compact>true</Compact>` into `ImageInstall/OSImage`.
    #[serde(default = "default_true")]
    pub compact_installation: bool,
    /// Runs the bundled profile at first logon.
    #[serde(default)]
    pub run_profile_at_logon: bool,
}

impl Default for AnswerOptions {
    fn default() -> Self {
        Self {
            image_index: 1,
            edition_id: "Professional".to_owned(),
            architecture: "amd64".to_owned(),
            local_account: true,
            dark_mode: true,
            pause_updates_during_oobe: true,
            compact_installation: true,
            run_profile_at_logon: false,
        }
    }
}

pub fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Where `$OEM$` content lands on the installed system.
const BUNDLE_DIRECTORY: &str = r"%WINDIR%\Setup\Scripts\WindowCraft";

fn run_synchronous(commands: &[String]) -> String {
    let mut body = String::new();
    for (index, command) in commands.iter().enumerate() {
        body.push_str(&format!(
            "        <RunSynchronousCommand wcm:action=\"add\">\n          <Order>{}</Order>\n          <Path>{}</Path>\n        </RunSynchronousCommand>\n",
            index + 1,
            escape_xml(command)
        ));
    }
    format!("      <RunSynchronous>\n{body}      </RunSynchronous>\n")
}

fn component(name: &str, architecture: &str, body: &str) -> String {
    format!(
        "    <component name=\"{name}\" processorArchitecture=\"{architecture}\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\">\n{body}    </component>\n"
    )
}

fn pause_updates() -> [String; 2] {
    // Each RunSynchronousCommand path is limited to 259 characters.
    // Mark the pause only if the image has no existing update policy.
    [
        format!(r#"cmd.exe /d /c reg.exe query "{AU_POLICY}" /v NoAutoUpdate >nul 2>&1 || reg.exe add {SETUP_KEY} /v {OOBE_PAUSE_MARKER} /t REG_DWORD /d 1 /f"#),
        format!(r#"cmd.exe /d /c reg.exe query {SETUP_KEY} /v {OOBE_PAUSE_MARKER} >nul 2>&1 & if errorlevel 1 (ver >nul) else reg.exe add "{AU_POLICY}" /v NoAutoUpdate /t REG_DWORD /d 1 /f"#),
    ]
}

fn resume_updates() -> String {
    // A later policy can replace the temporary DWORD before the first logon.
    let marker = format!(r#"{SETUP_KEY} /v {OOBE_PAUSE_MARKER}"#);
    let policy = format!(r#""{AU_POLICY}" /v NoAutoUpdate"#);
    let check = format!(r#"reg.exe query {policy} 2>nul | findstr.exe /r /c:"REG_DWORD *0x1$" >nul"#);
    let clear = format!(r#"(if errorlevel 1 (ver >nul) else (reg.exe delete {policy} /f))"#);
    format!(
        "(reg.exe query {marker} >nul 2>&1 & if errorlevel 1 (ver >nul) else ({check} & {clear} && reg.exe delete {marker} /f))"
    )
}

fn first_logon_command(options: &AnswerOptions) -> Option<String> {
    // Setup can start all FirstLogonCommands at once. Wait for the app before
    // removing its two files, without touching an existing user's snapshots.
    let mut logon = Vec::new();
    if options.pause_updates_during_oobe {
        // Windows can skip SetupComplete when it detects an OEM product key.
        logon.push(resume_updates());
    }
    if options.dark_mode {
        // The first account may already exist when SetupComplete edits Default.
        for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
            logon.push(format!(
                r#"reg.exe add "HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize" /v {name} /t REG_DWORD /d 0 /f"#
            ));
        }
    }
    if options.run_profile_at_logon {
        logon.push(format!(
            r#"pushd "{BUNDLE_DIRECTORY}" && (start "" /wait ".\windowcraft.exe" --config ".\profile.json" --run & set "wcResult=!errorlevel!" & del /q "windowcraft.exe" "profile.json" & popd & rd "{BUNDLE_DIRECTORY}" & exit /b !wcResult!)"#
        ));
    }
    (!logon.is_empty()).then(|| format!("cmd.exe /d /v:on /c {}", logon.join(" & ")))
}

/// Generates `autounattend.xml` for a single-edition install image.
///
/// Disks, user accounts, passwords, AutoLogon, product keys and EULA acceptance
/// are omitted so Setup prompts for them normally. Hardware bypass keys live in
/// `boot.wim`'s offline `SYSTEM` hive.
pub fn autounattend(options: &AnswerOptions) -> String {
    let arch = escape_xml(&options.architecture);
    let compact = if options.compact_installation {
        "          <Compact>true</Compact>\n"
    } else {
        ""
    };
    let pe_body = format!(
        "      <ImageInstall>\n        <OSImage>\n{compact}          <InstallFrom>\n            <MetaData wcm:action=\"add\">\n              <Key>/IMAGE/INDEX</Key>\n              <Value>{}</Value>\n            </MetaData>\n          </InstallFrom>\n        </OSImage>\n      </ImageInstall>\n      <DynamicUpdate>\n        <WillShowUI>OnError</WillShowUI>\n      </DynamicUpdate>\n      <UserData>\n      </UserData>\n",
        options.image_index
    );
    let pe = component("Microsoft-Windows-Setup", &arch, &pe_body);

    let mut commands = Vec::new();
    if options.local_account {
        commands.push(
            r#"reg add "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\OOBE" /v BypassNRO /t REG_DWORD /d 1 /f"#
                .to_owned(),
        );
    }
    if options.pause_updates_during_oobe {
        commands.extend(pause_updates());
    }
    let specialize = if !commands.is_empty() {
        format!(
            "  <settings pass=\"specialize\">\n{}  </settings>\n",
            component("Microsoft-Windows-Deployment", &arch, &run_synchronous(&commands))
        )
    } else {
        String::new()
    };

    let theme = if options.dark_mode {
        "      <Themes>\n        <WindowColor>Automatic</WindowColor>\n        <SystemUsesLightTheme>false</SystemUsesLightTheme>\n        <UWPAppsUseLightTheme>false</UWPAppsUseLightTheme>\n      </Themes>\n"
    } else {
        ""
    };
    let accounts = if options.local_account {
        "        <HideOnlineAccountScreens>true</HideOnlineAccountScreens>\n        <HideWirelessSetupInOOBE>false</HideWirelessSetupInOOBE>\n"
    } else {
        ""
    };
    let first_logon = if let Some(command) = first_logon_command(options) {
        let line = escape_xml(&command);
        format!(
            "      <FirstLogonCommands>\n        <SynchronousCommand wcm:action=\"add\">\n          <Order>1</Order>\n          <CommandLine>{line}</CommandLine>\n          <Description>Apply WindowCraft setup choices</Description>\n        </SynchronousCommand>\n      </FirstLogonCommands>\n"
        )
    } else {
        String::new()
    };
    let oobe = component(
        "Microsoft-Windows-Shell-Setup",
        &arch,
        &format!(
            "      <ConfigureChatAutoInstall>false</ConfigureChatAutoInstall>\n{theme}{first_logon}      <OOBE>\n        <HideOEMRegistrationScreen>true</HideOEMRegistrationScreen>\n{accounts}        <ProtectYourPC>3</ProtectYourPC>\n      </OOBE>\n"
        ),
    );

    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<unattend xmlns=\"urn:schemas-microsoft-com:unattend\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\">\n  <settings pass=\"windowsPE\">\n{pe}  </settings>\n{specialize}  <settings pass=\"oobeSystem\">\n{oobe}  </settings>\n</unattend>\n"
    )
}

/// `sources\ei.cfg`. Removing `PID.txt` as well stops an OEM key in firmware
/// from forcing the Home edition.
pub fn ei_cfg(edition_id: &str) -> String {
    let id = edition_id.trim();
    let mut cfg = String::new();
    // A single-edition export still has an image index when the WIM lacks EDITIONID.
    if !id.is_empty() && !id.contains(['\r', '\n', '[', ']', '\0']) {
        cfg.push_str(&format!("[EditionID]\r\n{id}\r\n"));
    }
    cfg.push_str("[Channel]\r\nRetail\r\n[VL]\r\n0\r\n");
    cfg
}

/// Builds a batch fragment that removes deferred CBS packages on first boot.
pub fn deferred_removal_fragment(packages: &[String]) -> String {
    let mut script = String::new();
    for package in packages {
        if package.is_empty()
            || !package
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'~'))
        {
            continue;
        }
        script.push_str(&format!(
            "\"%SystemRoot%\\System32\\dism.exe\" /English /Online /Remove-Package /PackageName:{package} /NoRestart\r\n"
        ));
    }
    script
}

/// First-boot script staged at `sources\$OEM$\$$\Setup\Scripts\SetupComplete.cmd`
/// for offline-serviced images.
pub fn setup_complete_for_build(options: &AnswerOptions, deferred_fragment: &str) -> String {
    let mut script = String::from("@echo off\r\nrem Generated by WindowCraft ISO Studio.\r\n");
    if options.pause_updates_during_oobe {
        script.push_str(&resume_updates());
        script.push_str("\r\n");
    }
    if !deferred_fragment.trim().is_empty() {
        for line in deferred_fragment.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                script.push_str(trimmed);
                script.push_str("\r\n");
            }
        }
    }
    // Windows 11 26H2 ignores <Themes> in autounattend.xml, so dark mode is also
    // written to the Default user hive that every new account inherits.
    if options.dark_mode {
        script.push_str("reg load \"HKLM\\WC_DEFAULT\" \"%SystemDrive%\\Users\\Default\\NTUSER.DAT\"\r\n");
        for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
            script.push_str(&format!(
                "reg add \"HKLM\\WC_DEFAULT\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\" /v {name} /t REG_DWORD /d 0 /f\r\n"
            ));
        }
        script.push_str("reg unload \"HKLM\\WC_DEFAULT\"\r\n");
    }
    script
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answer_file_pins_index_one_and_follows_offline_rules() {
        let xml = autounattend(&AnswerOptions::default());
        assert!(xml.contains("<Key>/IMAGE/INDEX</Key>"));
        assert!(xml.contains("<Value>1</Value>"));
        assert!(xml.contains("<Compact>true</Compact>"));
        assert!(xml.contains("<DynamicUpdate>"));
        assert!(xml.contains("<WillShowUI>OnError</WillShowUI>"));
        assert!(xml.contains("<UserData>"));
        assert!(xml.contains("<HideOEMRegistrationScreen>true</HideOEMRegistrationScreen>"));
        assert!(xml.contains("<HideOnlineAccountScreens>true</HideOnlineAccountScreens>"));
        assert!(xml.contains("<ConfigureChatAutoInstall>false</ConfigureChatAutoInstall>"));
        assert!(xml.contains("BypassNRO"));
        assert!(xml.contains("<SystemUsesLightTheme>false</SystemUsesLightTheme>"));

        // Hardware bypass is in boot.wim; product keys, accounts and EULA are never auto-set.
        assert!(!xml.contains("LabConfig"));
        assert!(!xml.contains("ProductKey"));
        assert!(!xml.contains("AcceptEula"));
        assert!(!xml.contains("HideEULAPage"));
        assert!(!xml.contains("UserAccounts"));
        assert!(!xml.contains("AutoLogon"));
        assert!(!xml.contains("Password"));
    }

    #[test]
    fn answer_file_toggles_local_account_and_compact_independently() {
        let local_off = autounattend(&AnswerOptions { local_account: false, compact_installation: true, ..AnswerOptions::default() });
        assert!(!local_off.contains("BypassNRO"));
        assert!(local_off.contains("NoAutoUpdate"), "the update pause still needs the specialize pass");
        assert!(!local_off.contains("HideOnlineAccountScreens"));
        assert!(local_off.contains("<HideOEMRegistrationScreen>true</HideOEMRegistrationScreen>"));
        assert!(local_off.contains("<Compact>true</Compact>"));

        let compact_off = autounattend(&AnswerOptions { local_account: true, compact_installation: false, ..AnswerOptions::default() });
        assert!(compact_off.contains("BypassNRO"));
        assert!(compact_off.contains("HideOnlineAccountScreens"));
        assert!(!compact_off.contains("<Compact>"));
    }

    #[test]
    fn setup_and_first_logon_can_both_lift_the_temporary_pause() {
        let xml = autounattend(&AnswerOptions::default());
        assert!(xml.contains("/v NoAutoUpdate /t REG_DWORD /d 1"));
        let [mark, pause] = pause_updates();
        assert!(mark.contains("/v NoAutoUpdate >nul 2>&1 || reg.exe add"));
        assert!(pause.find(OOBE_PAUSE_MARKER).unwrap() < pause.find("NoAutoUpdate").unwrap());
        assert!(xml.find(&escape_xml(&mark)).unwrap() < xml.find(&escape_xml(&pause)).unwrap());
        for path in xml.split("<Path>").skip(1) {
            let (command, _) = path.split_once("</Path>").unwrap();
            assert!(command.len() <= 259, "RunSynchronousCommand is too long: {command}");
        }
        let lifted = setup_complete_for_build(&AnswerOptions::default(), "");
        assert!(lifted.contains(&resume_updates()));
        assert!(lifted.find(OOBE_PAUSE_MARKER).unwrap() < lifted.find("NoAutoUpdate /f").unwrap());
        assert!(lifted.find("NoAutoUpdate /f").unwrap() < lifted.rfind(OOBE_PAUSE_MARKER).unwrap());
        assert!(xml.split_once("<FirstLogonCommands>").unwrap().1.contains(&escape_xml(&resume_updates())));
        let unpaused = AnswerOptions { pause_updates_during_oobe: false, ..AnswerOptions::default() };
        assert!(!autounattend(&unpaused).contains("NoAutoUpdate"));
        assert!(!setup_complete_for_build(&unpaused, "").contains("NoAutoUpdate"));
    }

    #[test]
    fn dark_mode_reaches_the_default_profile() {
        let dark = setup_complete_for_build(&AnswerOptions::default(), "");
        let theme = dark.find("AppsUseLightTheme").expect("dark mode in the Default hive");
        assert!(dark.find("reg load").unwrap() < theme && theme < dark.find("reg unload").unwrap());
        let light = AnswerOptions { dark_mode: false, ..AnswerOptions::default() };
        assert!(!setup_complete_for_build(&light, "").contains("AppsUseLightTheme"));
    }

    #[test]
    fn answer_file_never_configures_disks() {
        let xml = autounattend(&AnswerOptions::default());
        assert!(!xml.contains("DiskConfiguration"), "Setup must always ask where to install");
        assert!(!xml.contains("WillWipeDisk"));
    }

    #[test]
    fn options_can_turn_every_optional_change_off() {
        let xml = autounattend(&AnswerOptions {
            local_account: false,
            dark_mode: false,
            pause_updates_during_oobe: false,
            compact_installation: false,
            run_profile_at_logon: false,
            ..AnswerOptions::default()
        });
        assert!(!xml.contains("LabConfig"));
        assert!(!xml.contains("BypassNRO"));
        assert!(!xml.contains("Themes"));
        assert!(!xml.contains("Compact"));
        assert!(!xml.contains("pass=\"specialize\""));
        assert!(xml.contains("/IMAGE/INDEX"));
        assert!(xml.contains("<ConfigureChatAutoInstall>false</ConfigureChatAutoInstall>"));
    }

    #[test]
    fn output_is_balanced_xml() {
        let xml = autounattend(&AnswerOptions::default());
        for element in ["unattend", "settings", "component", "RunSynchronous", "OOBE", "ImageInstall", "UserData", "DynamicUpdate"] {
            let open = xml.matches(&format!("<{element}>")).count() + xml.matches(&format!("<{element} ")).count();
            let close = xml.matches(&format!("</{element}>")).count();
            assert_eq!(open, close, "{element}");
        }
        assert!(xml.contains("&quot;"), "quotes in commands must be escaped");
    }

    #[test]
    fn hostile_values_are_escaped() {
        assert_eq!(escape_xml("a<b>&\"'"), "a&lt;b&gt;&amp;&quot;&apos;");
        let xml = autounattend(&AnswerOptions { architecture: "x\"><evil".to_owned(), ..AnswerOptions::default() });
        assert!(!xml.contains("<evil"));
    }

    #[test]
    fn edition_config_does_not_write_a_blank_or_multiline_id() {
        for id in ["", "  ", "\t\r\n", "Core\r\n[Channel]\r\nOEM"] {
            assert_eq!(ei_cfg(id), "[Channel]\r\nRetail\r\n[VL]\r\n0\r\n");
        }
        assert_eq!(ei_cfg(" Professional "), ei_cfg("Professional"));
    }

    #[test]
    fn edition_config_is_retail() {
        let cfg = ei_cfg("Professional");
        assert!(cfg.starts_with("[EditionID]\r\nProfessional\r\n"));
        assert!(cfg.contains("[Channel]\r\nRetail"));
    }

    #[test]
    fn deferred_fragment_formats_dism_online_removal_and_embeds_into_setup_complete() {
        let fragment = deferred_removal_fragment(&[
            "Microsoft-Windows-Test-Package~31bf3856ad364e35~amd64~~10.0.26100.1".to_owned(),
            "bad & injection".to_owned(),
        ]);
        assert!(fragment.contains("/Online /Remove-Package /PackageName:Microsoft-Windows-Test-Package"));
        assert!(!fragment.contains("injection"));

        let script = setup_complete_for_build(&AnswerOptions::default(), &fragment);
        assert!(script.contains("/Online /Remove-Package"));
        assert!(script.contains("AppsUseLightTheme"));
        assert!(script.contains("reg unload \"HKLM\\WC_DEFAULT\""));
    }

    #[test]
    fn first_logon_waits_for_the_bundle_and_preserves_unrelated_data() {
        let options = AnswerOptions { run_profile_at_logon: true, ..AnswerOptions::default() };
        let xml = autounattend(&options);
        assert_eq!(xml.matches("<CommandLine>").count(), 1);
        let command = first_logon_command(&options).unwrap();
        assert!(command.encode_utf16().count() <= 1024, "FirstLogonCommands is too long");
        assert!(command.contains("REG_DWORD *0x1$"));
        let apply = xml.find(r#"start &quot;&quot; /wait &quot;.\windowcraft.exe&quot; --config"#).unwrap();
        assert!(xml.find(&escape_xml(&resume_updates())).unwrap() < apply);
        let remove = xml.find("del /q &quot;windowcraft.exe&quot; &quot;profile.json&quot;").unwrap();
        assert!(apply < remove);
        assert!(xml.contains("&amp;&amp; (start"));
        assert!(xml.contains("/v:on") && xml.contains("exit /b !wcResult!"));
        assert!(xml.find("wcResult=!errorlevel!").unwrap() < remove);
        assert!(!xml.contains("--purge-data") && !xml.contains("rd /s"));
        assert!(!xml.contains(" & "));
    }

    #[test]
    fn first_user_gets_dark_mode_even_if_setup_already_copied_the_default_profile() {
        let xml = autounattend(&AnswerOptions::default());
        assert_eq!(xml.matches(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").count(), 2);
        for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
            assert!(xml.contains(&format!("/v {name} /t REG_DWORD /d 0 /f")));
        }
        assert!(!xml.contains("windowcraft.exe"));
        let light = AnswerOptions { dark_mode: false, pause_updates_during_oobe: false, ..AnswerOptions::default() };
        assert!(!autounattend(&light).contains("FirstLogonCommands"));
        let apps = autounattend(&AnswerOptions { run_profile_at_logon: true, ..light });
        assert!(apps.contains("--config"));
        assert!(!apps.contains("Personalize"));
    }

}
