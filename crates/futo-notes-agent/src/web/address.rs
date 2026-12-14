//! Which addresses fetch_page may connect to: public unicast only.
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// False for loopback, private, link-local, multicast, shared (CGNAT, Tailscale),
/// documentation, benchmarking, reserved and unspecified addresses, for IPv6 outside
/// global unicast, and for IPv6 forms that embed such an IPv4 address.
pub(crate) fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => public_v4(ip),
        IpAddr::V6(ip) => public_v6(ip),
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_documentation()
        || a == 0
        || (a == 100 && (b & 0xc0) == 64)
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b & 0xfe) == 18)
        || a >= 240)
}

/// Global unicast (2000::/3) only, the space every public allocation comes from, less
/// its special-purpose blocks. Two forms that embed an IPv4 address are judged by that
/// address: IPv4-mapped (::ffff:0:0/96) and the well-known NAT64 prefix (64:ff9b::/96).
///
/// Gap: a carrier's own NAT64 prefix (RFC 6052 lets an operator pick any) looks like an
/// ordinary global address, so the IPv4 address inside it is not checked.
fn public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return public_v4(v4);
    }
    let s = ip.segments();
    let embedded = |high: u16, low: u16| {
        let [a, b] = high.to_be_bytes();
        let [c, d] = low.to_be_bytes();
        Ipv4Addr::new(a, b, c, d)
    };
    if s[0] == 0x64 && s[1] == 0xff9b && s[2..6] == [0; 4] {
        return public_v4(embedded(s[6], s[7]));
    }
    // 6to4 carries an IPv4 address too.
    if s[0] == 0x2002 {
        return public_v4(embedded(s[1], s[2]));
    }
    (s[0] & 0xe000) == 0x2000
        && !((s[0] == 0x2001 && s[1] < 0x0200) // 2001::/23: Teredo, benchmarking, ORCHID
            || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
            || (s[0] == 0x3fff && s[1] < 0x1000)) // documentation 3fff::/20
}
