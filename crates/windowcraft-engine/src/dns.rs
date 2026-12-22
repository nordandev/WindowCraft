// Made by Nordan
//! Adapter enumeration and DNS configuration through IP Helper.

use crate::error::{EngineError, Result};
use crate::win::{from_pcwstr, wide};
use std::net::IpAddr;
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_NO_DATA};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6, SOCKET_ADDRESS};
use windows::core::{GUID, PCWSTR, PWSTR};
use windowcraft_config::DnsProvider;

const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
const IF_TYPE_TUNNEL: u32 = 131;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adapter {
    pub guid: GUID,
    pub name: String,
    pub description: String,
    pub up: bool,
    pub dns_servers: Vec<IpAddr>,
}

/// # Safety
/// `address` must be a socket address returned by `GetAdaptersAddresses`.
unsafe fn socket_ip(address: &SOCKET_ADDRESS) -> Option<IpAddr> {
    if address.lpSockaddr.is_null() {
        return None;
    }
    // SAFETY: Guaranteed by the caller. The family field is common to all
    // sockaddr types and read before the concrete type is chosen.
    unsafe {
        match (*address.lpSockaddr).sa_family {
            AF_INET => {
                let raw = address.lpSockaddr.cast::<SOCKADDR_IN>();
                Some(IpAddr::from((*raw).sin_addr.S_un.S_addr.to_ne_bytes()))
            }
            AF_INET6 => {
                let raw = address.lpSockaddr.cast::<SOCKADDR_IN6>();
                Some(IpAddr::from((*raw).sin6_addr.u.Byte))
            }
            _ => None,
        }
    }
}

fn parse_guid(text: &str) -> Option<GUID> {
    let trimmed = text.trim_matches(['{', '}']).replace('-', "");
    u128::from_str_radix(&trimmed, 16).ok().map(GUID::from_u128)
}

pub fn adapters() -> Result<Vec<Adapter>> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    let family = u32::from(AF_UNSPEC.0);
    let mut size = 16 * 1024u32;
    for _ in 0..4 {
        // u64 storage keeps the linked records aligned.
        let mut storage = vec![0u64; (size as usize).div_ceil(8)];
        let first = storage.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: `storage` provides `size` writable, aligned bytes.
        let status = unsafe { GetAdaptersAddresses(family, flags, None, Some(first), &mut size) };
        if status == ERROR_BUFFER_OVERFLOW.0 {
            continue;
        }
        if status == ERROR_NO_DATA.0 {
            return Ok(Vec::new());
        }
        if status != 0 {
            return Err(EngineError::win32("GetAdaptersAddresses", "adapters", status));
        }

        let mut adapters = Vec::new();
        let mut cursor = first.cast_const();
        while !cursor.is_null() {
            // SAFETY: The API wrote a linked list inside `storage`, which
            // stays alive until this loop ends.
            let record = unsafe { &*cursor };
            cursor = record.Next;
            if record.IfType == IF_TYPE_SOFTWARE_LOOPBACK || record.IfType == IF_TYPE_TUNNEL {
                continue;
            }
            // SAFETY: The name is a valid ANSI string inside `storage`.
            let guid_text = unsafe { record.AdapterName.to_string() }.unwrap_or_default();
            let Some(guid) = parse_guid(&guid_text) else { continue };

            let mut dns_servers = Vec::new();
            let mut server = record.FirstDnsServerAddress.cast_const();
            while !server.is_null() {
                // SAFETY: As above, each node is inside `storage`.
                let node = unsafe { &*server };
                // SAFETY: The address belongs to the same API result.
                if let Some(ip) = unsafe { socket_ip(&node.Address) } {
                    dns_servers.push(ip);
                }
                server = node.Next;
            }
            adapters.push(Adapter {
                guid,
                // SAFETY: Both strings are valid and inside `storage`.
                name: unsafe { from_pcwstr(PCWSTR(record.FriendlyName.0)) },
                // SAFETY: As above.
                description: unsafe { from_pcwstr(PCWSTR(record.Description.0)) },
                up: record.OperStatus == IfOperStatusUp,
                dns_servers,
            });
        }
        return Ok(adapters);
    }
    Err(EngineError::Invalid("adapter list kept growing".to_owned()))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct DnsSettings {
    servers: String,
    doh: Vec<Doh>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Doh {
    index: u32,
    flags: u64,
    template: Option<String>,
}

impl DnsSettings {
    fn provider(primary: &str, secondary: &str, template: &str) -> Self {
        Self {
            servers: format!("{primary},{secondary}"),
            doh: (0..2).map(|index| Doh {
                index,
                flags: u64::from(DNS_DOH_SERVER_SETTINGS_ENABLE | DNS_DOH_SERVER_SETTINGS_FALLBACK_TO_UDP),
                template: Some(template.to_owned()),
            }).collect(),
        }
    }

    fn read(guid: GUID, ipv6: bool) -> Result<Self> {
        let mut settings = DNS_INTERFACE_SETTINGS3 {
            Version: DNS_INTERFACE_SETTINGS_VERSION3,
            Flags: if ipv6 { u64::from(DNS_SETTING_IPV6) } else { 0 },
            ..Default::default()
        };
        // SAFETY: Version 3 selects the full layout. Windows owns all nested pointers until free.
        let status = unsafe { GetInterfaceDnsSettings(guid, (&raw mut settings).cast()) };
        if status.is_err() {
            return Err(EngineError::win32("GetInterfaceDnsSettings", format!("{guid:?}"), status.0));
        }
        // SAFETY: The call succeeded. Copy only static DNS, since effective servers can come from DHCP.
        let result = unsafe { Self::copy_static(&settings) };
        // SAFETY: Release the API allocation once, including on an unsupported property.
        unsafe { FreeInterfaceDnsSettings((&raw mut settings).cast()) };
        result
    }

    /// # Safety
    /// The settings and all pointed-to records must be a live GetInterfaceDnsSettings result.
    unsafe fn copy_static(settings: &DNS_INTERFACE_SETTINGS3) -> Result<Self> {
        // SAFETY: NameServer is optional and belongs to the supplied settings.
        let servers = unsafe { from_pcwstr(PCWSTR(settings.NameServer.0)) };
        let mut doh = Vec::new();
        for i in 0..settings.cServerProperties as usize {
            // SAFETY: Windows supplies cServerProperties records.
            let entry = unsafe { &*settings.ServerProperties.add(i) };
            if entry.Version != DNS_SERVER_PROPERTY_VERSION1 || entry.Type != DnsServerDohProperty {
                return Err(EngineError::Unsupported("unknown DNS server property".into()));
            }
            // SAFETY: Type was checked above. A null record cannot be restored safely.
            let record = unsafe { entry.Property.DohSettings.as_ref() }
                .ok_or_else(|| EngineError::Invalid("empty DNS server property".into()))?;
            let template = (!record.Template.is_null()).then(|| {
                // SAFETY: The non-null template belongs to this DoH record.
                unsafe { from_pcwstr(PCWSTR(record.Template.0)) }
            });
            doh.push(Doh { index: entry.ServerIndex, flags: record.Flags, template });
        }
        doh.sort_by_key(|item| item.index);
        Ok(Self { servers, doh })
    }

    fn write(&self, guid: GUID, ipv6: bool) -> Result<()> {
        let mut servers = wide(&self.servers);
        let mut templates: Vec<_> = self.doh.iter().map(|d| d.template.as_ref().map(wide)).collect();
        let mut records: Vec<_> = self.doh.iter().zip(&mut templates).map(|(d, text)| DNS_DOH_SERVER_SETTINGS {
            Template: text.as_mut().map_or(PWSTR::null(), |s| PWSTR(s.as_mut_ptr())),
            Flags: d.flags,
        }).collect();
        let mut properties: Vec<_> = self.doh.iter().zip(&mut records).map(|(d, record)| DNS_SERVER_PROPERTY {
            Version: DNS_SERVER_PROPERTY_VERSION1,
            ServerIndex: d.index,
            Type: DnsServerDohProperty,
            Property: DNS_SERVER_PROPERTY_TYPES { DohSettings: record },
        }).collect();
        let mut flags = DNS_SETTING_NAMESERVER;
        if ipv6 {
            flags |= DNS_SETTING_IPV6;
        }
        if !properties.is_empty() {
            flags |= DNS_SETTING_DOH;
        }
        let settings = DNS_INTERFACE_SETTINGS3 {
            Version: DNS_INTERFACE_SETTINGS_VERSION3,
            Flags: u64::from(flags),
            NameServer: PWSTR(servers.as_mut_ptr()),
            cServerProperties: properties.len() as u32,
            ServerProperties: if properties.is_empty() { core::ptr::null_mut() } else { properties.as_mut_ptr() },
            ..Default::default()
        };
        // SAFETY: All backing vectors stay alive and keep their addresses for this call.
        let status = unsafe { SetInterfaceDnsSettings(guid, (&raw const settings).cast()) };
        if status.is_err() {
            return Err(EngineError::win32("SetInterfaceDnsSettings", format!("{guid:?}"), status.0));
        }
        Ok(())
    }
}

fn update_all(
    interfaces: &[GUID],
    desired: &[DnsSettings; 2],
    cancel: &crate::CancelToken,
    read: impl Fn(GUID, bool) -> Result<DnsSettings>,
    write: impl Fn(&DnsSettings, GUID, bool) -> Result<()>,
) -> Result<usize> {
    if interfaces.is_empty() {
        return Err(EngineError::Network("no connected adapter".into()));
    }
    let mut changes = Vec::new();
    for &guid in interfaces {
        for ipv6 in [false, true] {
            cancel.check()?;
            let before = read(guid, ipv6)?;
            if before != desired[usize::from(ipv6)] {
                changes.push((guid, ipv6, before));
            }
        }
    }
    let save = |target: &DnsSettings, guid, ipv6| -> Result<()> {
        write(target, guid, ipv6)?;
        if read(guid, ipv6)? != *target {
            return Err(EngineError::Network(format!("DNS settings did not match on {guid:?}")));
        }
        Ok(())
    };
    let mut attempted = 0;
    let result = changes.iter().try_for_each(|&(guid, ipv6, _)| {
        cancel.check()?;
        attempted += 1;
        save(&desired[usize::from(ipv6)], guid, ipv6)?;
        cancel.check()
    });
    if let Err(error) = result {
        let mut failures = Vec::new();
        for (guid, ipv6, original) in changes.into_iter().take(attempted).rev() {
            if read(guid, ipv6).is_ok_and(|current| current == original) {
                continue;
            }
            if let Err(reason) = save(&original, guid, ipv6) {
                failures.push(format!("{guid:?} IPv{}: {reason}", if ipv6 { 6 } else { 4 }));
            }
        }
        if !failures.is_empty() {
            return Err(EngineError::Network(format!("{error}. DNS rollback failed on {}", failures.join(", "))));
        }
        return Err(error);
    }
    Ok(interfaces.len())
}

/// Set both address families on connected adapters, or clear static DNS with None.
pub fn configure(provider: Option<&DnsProvider>, cancel: &crate::CancelToken) -> Result<usize> {
    cancel.check()?;
    let desired = provider.map(|p| [
        DnsSettings::provider(&p.primary, &p.secondary, &p.doh_template),
        DnsSettings::provider(&p.primary6, &p.secondary6, &p.doh_template),
    ]).unwrap_or_default();
    let interfaces: Vec<_> = adapters()?.into_iter().filter(|a| a.up).map(|a| a.guid).collect();
    let result = update_all(&interfaces, &desired, cancel, DnsSettings::read, DnsSettings::write);
    flush_cache();
    result
}

pub fn set_provider(provider: &DnsProvider) -> Result<usize> {
    configure(Some(provider), &crate::CancelToken::new())
}

pub fn reset_to_dhcp() -> Result<usize> {
    configure(None, &crate::CancelToken::new())
}

/// Flushes the resolver cache. Failure only delays propagation.
pub fn flush_cache() {
    type Flush = unsafe extern "system" fn() -> windows::core::BOOL;
    if let Ok(library) = crate::dynlib::DynLib::load("dnsapi.dll") {
        // SAFETY: The export takes no arguments and returns BOOL.
        if let Ok(flush) = unsafe { library.symbol::<Flush>(c"DnsFlushResolverCache") } {
            // SAFETY: `library` outlives the call.
            let _ = unsafe { flush() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_guid_strings() {
        let guid = parse_guid("{A1B2C3D4-0000-1111-2222-333344445555}").unwrap();
        assert_eq!(guid, GUID::from_u128(0xA1B2C3D4_0000_1111_2222_333344445555));
        assert!(parse_guid("not-a-guid").is_none());
    }

    #[test]
    fn parse_guid_handles_unbraced_lowercase_boundaries_and_rejects_invalid_hex() {
        assert_eq!(
            parse_guid("a1b2c3d4-e5f6-7890-abcd-ef0123456789"),
            Some(GUID::from_u128(0xa1b2c3d4_e5f6_7890_abcd_ef0123456789))
        );
        assert_eq!(
            parse_guid("{00000000-0000-0000-0000-000000000000}"),
            Some(GUID::from_u128(0))
        );
        assert_eq!(
            parse_guid("{FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF}"),
            Some(GUID::from_u128(u128::MAX))
        );
        assert!(parse_guid("").is_none());
        assert!(parse_guid("{}").is_none());
        assert!(parse_guid("----").is_none());
        assert!(parse_guid("{00000000-0000-0000-0000-00000000000G}").is_none());
        assert!(parse_guid("100000000000000000000000000000000").is_none());
    }

    #[test]
    fn enumerates_adapters_without_elevation() {
        let adapters = adapters().unwrap();
        assert!(adapters.iter().all(|adapter| !adapter.name.is_empty()));
        assert!(adapters.iter().all(|adapter| !adapter.description.is_empty()));
        assert!(adapters.iter().all(|adapter| adapter.guid != GUID::zeroed()));
    }

    #[test]
    fn restores_static_doh_and_dhcp_after_denial_or_cancellation() {
        use std::cell::{Cell, RefCell};
        let original = DnsSettings::provider("1.1.1.1", "1.0.0.1", "https://example.net/dns-query");
        let target = [
            DnsSettings::provider("8.8.8.8", "8.8.4.4", "https://example.org/dns-query"),
            DnsSettings::provider("2001:db8::1", "2001:db8::2", "https://example.org/dns-query"),
        ];
        let interfaces = [GUID::from_u128(1), GUID::from_u128(2)];
        for failure in ["preflight", "denied", "partial", "cancel", "rollback", "mismatch"] {
            let cancel = crate::CancelToken::new();
            let start = [original.clone(), DnsSettings::default(), DnsSettings::default(), original.clone()];
            let state = RefCell::new(start.clone());
            let writes = Cell::new(0);
            let slot = |guid: GUID, ipv6: bool| 2 * usize::from(guid == interfaces[1]) + usize::from(ipv6);
            let result = update_all(&interfaces, &target, &cancel, |g, v| {
                if failure == "preflight" && slot(g, v) == 3 {
                    return Err(EngineError::Unsupported("test read".into()));
                }
                Ok(state.borrow()[slot(g, v)].clone())
            }, |settings, g, v| {
                let index = slot(g, v);
                writes.set(writes.get() + 1);
                if index == 2 && settings == &target[0] {
                    match failure {
                        "denied" | "rollback" => return Err(EngineError::NeedsElevation("test write".into())),
                        "cancel" => cancel.cancel(),
                        "partial" => {
                            state.borrow_mut()[index] = settings.clone();
                            return Err(EngineError::Invalid("failed after write".into()));
                        }
                        "mismatch" => return Ok(()),
                        _ => {}
                    }
                }
                if failure == "rollback" && index == 1 && settings == &start[1] {
                    return Err(EngineError::Network("test restore".into()));
                }
                state.borrow_mut()[index] = settings.clone();
                Ok(())
            });
            let err = result.unwrap_err();
            if failure == "rollback" {
                assert!(err.to_string().contains("DNS rollback failed"));
                assert_eq!(state.borrow()[0], original, "continue after a failed restore");
            } else {
                assert_eq!(state.into_inner(), start, "{failure}");
            }
            if failure == "preflight" {
                assert_eq!(writes.get(), 0);
            }
            if failure == "cancel" {
                assert!(matches!(err, EngineError::Cancelled));
            }
        }
    }

    #[test]
    fn disconnected_adapters_do_not_count_as_a_success() {
        assert!(update_all(&[], &Default::default(), &crate::CancelToken::new(),
            |_, _| unreachable!(), |_, _, _| unreachable!()).is_err());
    }

    #[test]
    fn settings_v3_is_the_larger_layout() {
        assert!(size_of::<DNS_INTERFACE_SETTINGS3>() > size_of::<DNS_INTERFACE_SETTINGS>());
    }
}
