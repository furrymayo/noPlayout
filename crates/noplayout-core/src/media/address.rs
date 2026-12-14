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

/// Classify one address. Mapped, compatible, SIIT, well-known NAT64 and 6to4 IPv6
/// forms are classified by their embedded IPv4 address. Local-use NAT64 is refused:
/// its embedded IPv4 position depends on a prefix length we cannot infer.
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
    let low = Ipv4Addr::from((u32::from(s[6]) << 16) | u32::from(s[7]));
    if s[..6] == [0; 6] {
        // IPv4-compatible ::a.b.c.d; :: and ::1 land in refused 0/8.
        return Some(low);
    }
    if s[..4] == [0; 4] && s[4] == 0xffff && s[5] == 0 {
        return Some(low); // IPv4-translated (SIIT) ::ffff:0:a.b.c.d.
    }
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return Some(low); // Well-known NAT64, never the ambiguous local-use /48.
    }
    if s[0] == 0x2002 {
        // 6to4 embeds IPv4 in bits 16–48, not the low 32 bits.
        return Some(Ipv4Addr::from((u32::from(s[1]) << 16) | u32::from(s[2])));
    }
    None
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
    // Embedded IPv4 has already been handled. Native IPv6 is public only within
    // global unicast 2000::/3, minus its special-purpose ranges. Fail closed elsewhere
    // (including local-use NAT64, discard-only, SRv6 SIDs and deprecated site-local).
    // Remove 2001::/23 protocol assignments and 3fff::/20 documentation.
    if (s[0] & 0xe000) == 0x2000
        && !(s[0] == 0x2001 && s[1] < 0x200)
        && !(s[0] == 0x3fff && (s[1] & 0xf000) == 0)
    {
        AddressClass::Public
    } else {
        AddressClass::Refused
    }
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
    let host = host.strip_suffix('.').unwrap_or(host);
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
            // Outside native global unicast: stricter ADR 0177 §4.3 policy.
            "fe00::1",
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
        ] {
            assert_eq!(classify(ip(public)), AddressClass::Public, "{public}");
        }
    }

    #[test]
    fn ipv6_embedding_and_special_purpose_tables() {
        use AddressClass::{Lan, Public, Refused};
        let mut mismatches = Vec::new();
        for (host, expected) in [
            ("::1", Refused),
            ("0:0:0:0:0:0:0:1", Refused),
            ("::", Refused),
            ("fe80::1", Refused),
            ("ff02::1", Refused),
            ("ff05::fb", Refused),
            ("::ffff:127.0.0.1", Refused),
            ("::ffff:7f00:1", Refused),
            ("0:0:0:0:0:ffff:7f00:1", Refused),
            ("::ffff:169.254.169.254", Refused),
            ("::ffff:0.0.0.0", Refused),
            ("64:ff9b::127.0.0.1", Refused),
            ("::ffff:10.0.0.1", Lan),
            ("::ffff:192.168.1.1", Lan),
            ("fd00::1", Lan),
            ("fc00::1", Lan),
            ("::127.0.0.1", Refused),
            ("::7f00:1", Refused),
            ("::169.254.169.254", Refused),
            ("::10.0.0.1", Lan),
            ("::192.168.1.1", Lan),
            ("::ffff:0:127.0.0.1", Refused),
            ("::ffff:0:10.0.0.1", Lan),
            ("2002:7f00:1::1", Refused),
            ("2002:a00:1::1", Lan),
            ("100::1", Refused),
            ("3fff::1", Refused),
            ("3fff:fff:ffff::1", Refused),
            ("2001:db8::1", Refused),
            ("2001::1", Refused),
            ("2001:1ff:ffff::1", Refused),
            ("5f00::1", Refused),
            ("fec0::1", Refused),
            ("feff:ffff::1", Refused),
            ("fe00::1", Refused),
            ("64:ff9b:1::808:808", Refused),
            ("64:ff9b:1:a00:0:500:808:808", Refused),
            ("64:ff9b:1::a9fe:1", Refused),
            ("64:ff9b::c0a8:101", Lan),
            ("::8.8.8.8", Public),
            ("::ffff:0:8.8.8.8", Public),
            ("2002:808:808::1", Public),
            ("64:ff9b::808:808", Public),
            ("2001:200::1", Public),
            ("3fff:1000::1", Public),
            ("2606:4700::1111", Public),
        ] {
            let url = super::super::parse_link(&format!("http://[{host}]/")).unwrap();
            let actual = classify(literal_ip(url.host_str().unwrap()).unwrap());
            if actual != expected {
                mismatches.push(format!("{host}: {actual:?}, expected {expected:?}"));
            }
        }
        assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
    }

    #[test]
    fn lan_approval_keys_round_trip_with_trailing_dot() {
        for (link, expected) in [
            ("http://nas.local/x.png", "nas.local:80"),
            ("http://NAS.Local:8080/x.png", "nas.local:8080"),
            ("http://nas.local./x.png", "nas.local:80"),
            ("https://nas.local.:8443/x.png", "nas.local:8443"),
            ("http://10.0.0.5/x.png", "10.0.0.5:80"),
            ("http://[fd00::1]:81/x.png", "[fd00::1]:81"),
            ("http://[::ffff:10.0.0.5]/x.png", "[::ffff:a00:5]:80"),
            ("http://ｎａｓ.local/x.png", "nas.local:80"),
        ] {
            let url = super::super::parse_link(link).unwrap();
            let key = lan_key(
                url.host_str().unwrap(),
                url.port_or_known_default().unwrap(),
            );
            assert_eq!(key, expected, "{link}");
            assert_eq!(
                parse_lan_host(&key).as_deref(),
                Some(key.as_str()),
                "{link}"
            );
        }
        let list = vec![lan_key("nas.local.", 80)];
        assert!(approved(&list, &lan_key("nas.local", 80)));
        assert!(!approved(&list, &lan_key("nas.local", 8080)));
        assert!(!approved(&list, &lan_key("other.local", 80)));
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
