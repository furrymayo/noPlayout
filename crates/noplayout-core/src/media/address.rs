//! Destination classes for the fetch guard (ADR 0177 §4.3) and LAN approval matching (§5.1).
//! Pure: every function here is a table lookup on an address or a string.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// What the resolver may do with an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressClass {
    /// Loopback, unspecified, link-local, multicast, broadcast and the IANA special-purpose
    /// reserved blocks: never connected to, approved or not (§4.3, §5.2).
    Refused,
    /// RFC 1918, CGNAT and ULA: connected to only for an approved `host:port` (§5).
    Lan,
    Public,
}

/// Classify one address. IPv4-mapped (`::ffff:0:0/96`) and NAT64 (`64:ff9b::/96`,
/// `64:ff9b:1::/48`) addresses are unmapped first, so the embedded IPv4 address decides.
pub fn classify(ip: IpAddr) -> AddressClass {
    match ip {
        IpAddr::V4(v4) => classify_v4(v4),
        IpAddr::V6(v6) => match embedded_v4(v6) {
            Some(v4) => classify_v4(v4),
            None => classify_v6(v6),
        },
    }
}

fn embedded_v4(v6: Ipv6Addr) -> Option<Ipv4Addr> {
    if let Some(v4) = v6.to_ipv4_mapped() {
        return Some(v4);
    }
    let s = v6.segments();
    // NAT64 well-known prefix 64:ff9b::/96 and the local-use prefix 64:ff9b:1::/48 both carry
    // the IPv4 address in the low 32 bits.
    let nat64 =
        s[0] == 0x64 && s[1] == 0xff9b && ((s[2] == 0 && s[3..6] == [0, 0, 0]) || s[2] == 1);
    nat64.then(|| {
        let bits = (u32::from(s[6]) << 16) | u32::from(s[7]);
        Ipv4Addr::from(bits)
    })
}

fn classify_v4(a: Ipv4Addr) -> AddressClass {
    let o = a.octets();
    let reserved = a.is_loopback()
        || a.is_unspecified()
        || o[0] == 0 // 0.0.0.0/8 "this network"
        || a.is_link_local() // 169.254/16
        || a.is_multicast() // 224/4
        || a.is_broadcast()
        || o[0] >= 240 // 240/4 reserved (includes broadcast)
        || a.is_documentation() // 192.0.2/24, 198.51.100/24, 203.0.113/24
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0/24 IETF protocol assignments
        || (o[0] == 198 && (o[1] & 0xfe) == 18); // 198.18/15 benchmarking
    if reserved {
        return AddressClass::Refused;
    }
    let lan = a.is_private() // 10/8, 172.16/12, 192.168/16
        || (o[0] == 100 && (o[1] & 0xc0) == 64); // 100.64/10 CGNAT
    if lan {
        AddressClass::Lan
    } else {
        AddressClass::Public
    }
}

fn classify_v6(a: Ipv6Addr) -> AddressClass {
    let s = a.segments();
    let reserved = a.is_loopback()
        || a.is_unspecified()
        || (s[0] & 0xffc0) == 0xfe80 // fe80::/10 link-local
        || a.is_multicast() // ff00::/8
        || (s[0] == 0x2001 && s[1] == 0xdb8); // 2001:db8::/32 documentation
    if reserved {
        return AddressClass::Refused;
    }
    if (s[0] & 0xfe00) == 0xfc00 {
        // fc00::/7 unique local
        return AddressClass::Lan;
    }
    AddressClass::Public
}

/// `localhost` and its subdomains are always refused by name (§4.3), before any lookup.
pub fn is_localhost_name(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host == "localhost" || host.ends_with(".localhost")
}

/// A host that is an IP literal (the `url` crate writes IPv6 hosts as `[::1]`).
pub fn literal_ip(host: &str) -> Option<IpAddr> {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse()
        .ok()
}

/// The approval key of a destination: the host as typed, lower-cased, and the explicit or
/// scheme-default port (§5.1).
pub fn lan_key(host: &str, port: u16) -> String {
    format!("{}:{port}", host.to_ascii_lowercase())
}

/// `key` is in the settings list `media.lanImageHosts` (§5.1). Entries are stored lower-cased;
/// the comparison ignores ASCII case anyway.
pub fn approved(list: &[String], key: &str) -> bool {
    list.iter().any(|h| h.eq_ignore_ascii_case(key))
}

/// Normalise a settings entry: `host:port` with a lower-cased host name or IP literal
/// (`[fd00::1]:80` for IPv6) and a port from 1 to 65535. `None` for anything else.
pub fn parse_lan_host(input: &str) -> Option<String> {
    let input = input.trim();
    let (host, port) = input.rsplit_once(':')?;
    let port: u16 = port.parse().ok()?;
    if port == 0 || host.is_empty() || host.len() > 253 {
        return None;
    }
    let host = host.to_ascii_lowercase();
    if host.starts_with('[') {
        // An IPv6 literal in brackets, and nothing else.
        let inner = host.strip_prefix('[')?.strip_suffix(']')?;
        inner.parse::<Ipv6Addr>().ok()?;
    } else if !host
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
    {
        return None;
    }
    Some(format!("{host}:{port}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn classifier_refuses_loopback_link_local_multicast_reserved_and_unmaps_v6_forms() {
        for refused in [
            "127.0.0.1",
            "127.255.255.254",
            "0.0.0.0",
            "0.1.2.3",
            "169.254.169.254",
            "224.0.0.1",
            "239.1.1.1",
            "255.255.255.255",
            "240.0.0.1",
            "192.0.2.10",
            "198.51.100.1",
            "203.0.113.7",
            "192.0.0.9",
            "198.18.0.1",
            "198.19.255.255",
            "::1",
            "::",
            "fe80::1",
            "febf::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.1.1",
            "64:ff9b::7f00:1",
            "64:ff9b:1::a9fe:1",
        ] {
            assert_eq!(classify(ip(refused)), AddressClass::Refused, "{refused}");
        }
        for lan in [
            "10.0.0.5",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.20",
            "100.64.0.1",
            "100.127.255.255",
            "fc00::1",
            "fd12:3456::1",
            "::ffff:10.0.0.5",
            "64:ff9b::c0a8:101",
        ] {
            assert_eq!(classify(ip(lan)), AddressClass::Lan, "{lan}");
        }
        for public in [
            "8.8.8.8",
            "93.184.216.34",
            "172.32.0.1",
            "100.128.0.1",
            "198.17.0.1",
            "198.20.0.1",
            "2606:4700::1111",
            "::ffff:8.8.8.8",
            "64:ff9b::808:808",
            "fe00::1",
        ] {
            assert_eq!(classify(ip(public)), AddressClass::Public, "{public}");
        }
    }

    #[test]
    fn localhost_names_literals_keys_and_settings_entries() {
        for name in [
            "localhost",
            "LOCALHOST",
            "localhost.",
            "a.localhost",
            "x.y.LocalHost.",
        ] {
            assert!(is_localhost_name(name), "{name}");
        }
        for name in [
            "localhost.example",
            "notlocalhost",
            "example.com",
            "img.test",
        ] {
            assert!(!is_localhost_name(name), "{name}");
        }
        assert_eq!(literal_ip("[::1]"), Some(ip("::1")));
        assert_eq!(literal_ip("10.0.0.5"), Some(ip("10.0.0.5")));
        assert_eq!(literal_ip("img.test"), None);
        assert_eq!(lan_key("Media.Local", 80), "media.local:80");
        let list = vec!["media.local:80".to_owned(), "[fd00::1]:8080".to_owned()];
        assert!(approved(&list, "MEDIA.LOCAL:80"));
        assert!(!approved(&list, "media.local:8080"));
        assert!(approved(&list, "[fd00::1]:8080"));
        assert_eq!(
            parse_lan_host(" Media.Local:80 ").as_deref(),
            Some("media.local:80")
        );
        assert_eq!(
            parse_lan_host("[FD00::1]:8080").as_deref(),
            Some("[fd00::1]:8080")
        );
        assert_eq!(
            parse_lan_host("10.0.0.5:8000").as_deref(),
            Some("10.0.0.5:8000")
        );
        for bad in [
            "media.local",
            "media.local:0",
            "media.local:70000",
            ":80",
            "[fd00::1:80",
            "[not-an-ip]:80",
            "bad host:80",
            ".media.local:80",
            "a..b:80",
            "http://media.local:80",
        ] {
            assert_eq!(parse_lan_host(bad), None, "{bad}");
        }
    }
}
