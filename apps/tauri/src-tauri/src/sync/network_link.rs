//! Whether this computer has any real network link at all.
//!
//! The webview's `navigator.onLine` cannot answer it on macOS: WebKit counts
//! any non-loopback interface with an address, and a VPN tunnel (Tailscale's
//! `utun`) keeps one with Wi-Fi off. A sync to a Tailscale address then times
//! out exactly like a dead server. The sync manager asks this only to explain a
//! transport failure — offline or reconnecting — never to skip a cycle, so a
//! wrong answer mislabels a failure and cannot stop sync.

use std::net::IpAddr;

/// Interfaces that carry no link of their own: loopback, tunnels that ride on
/// another interface, and host-only virtual bridges that are always up.
// Loopback needs no entry: its addresses are never routable.
const NOT_A_LINK: &[&str] = &[
    // Tunnels: macOS utun (Tailscale, iCloud Private Relay, VPNs), WireGuard,
    // Tailscale on Linux/Windows, IPsec, ZeroTier.
    "utun",
    "tun",
    "tap",
    "wg",
    "tailscale",
    "ipsec",
    "zt",
    // Host-only virtual networks: Docker, libvirt, VirtualBox, VMware,
    // Parallels, LXC, Podman, Hyper-V/WSL.
    "docker",
    "br-",
    "virbr",
    "vboxnet",
    "vmnet",
    "vmenet",
    // macOS vmnet/Internet Sharing bridges (bridge100, bridge101, …); bridge0
    // is the Thunderbolt bridge, a real link.
    "bridge1",
    "vnic",
    "lxc",
    "lxd",
    "podman",
    "cni",
    // Hyper-V's internal switches only: an External switch carries the host's
    // real address on `vEthernet (<name>)`.
    "vethernet (wsl",
    "vethernet (default switch",
];

fn is_link_interface(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    // Linux container pairs are `veth…`; Windows' `vEthernet (…)` shares the prefix.
    let container_pair = name.starts_with("veth") && !name.starts_with("vethernet");
    !container_pair && !NOT_A_LINK.iter().any(|prefix| name.starts_with(prefix))
}

/// An address that can reach past the local link: not loopback, not
/// unspecified, not link-local (IPv4 169.254/16, IPv6 fe80::/10). macOS keeps
/// link-local addresses on idle interfaces (awdl0, llw0, anpi*) with Wi-Fi off.
fn is_routable(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => !(v4.is_loopback() || v4.is_unspecified() || v4.is_link_local()),
        IpAddr::V6(v6) => {
            !(v6.is_loopback() || v6.is_unspecified() || (v6.segments()[0] & 0xffc0) == 0xfe80)
        }
    }
}

pub(crate) fn has_network_link<'a>(
    interfaces: impl IntoIterator<Item = (&'a str, IpAddr)>,
) -> bool {
    interfaces
        .into_iter()
        .any(|(name, address)| is_link_interface(name) && is_routable(address))
}

/// `true` when unsure: an unreadable interface list must not report offline.
/// Off the main thread: listing adapters can be slow on Windows.
#[tauri::command]
pub async fn network_link_up() -> bool {
    tauri::async_runtime::spawn_blocking(|| match if_addrs::get_if_addrs() {
        Ok(interfaces) => has_network_link(
            interfaces
                .iter()
                .map(|interface| (interface.name.as_str(), interface.ip())),
        ),
        Err(_) => true,
    })
    .await
    .unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::has_network_link;
    use std::net::IpAddr;

    fn link(interfaces: &[(&str, &str)]) -> bool {
        has_network_link(
            interfaces
                .iter()
                .map(|(name, address)| (*name, address.parse::<IpAddr>().unwrap())),
        )
    }

    #[test]
    fn a_macbook_with_wifi_off_and_tailscale_up_has_no_link() {
        assert!(!link(&[
            ("lo0", "127.0.0.1"),
            ("lo0", "::1"),
            ("awdl0", "fe80::1"),
            ("llw0", "fe80::2"),
            ("anpi0", "fe80::3"),
            ("utun0", "fe80::4"),
            ("utun6", "100.101.132.29"),
            ("utun6", "fd7a:115c:a1e0::1"),
        ]));
    }

    #[test]
    fn wifi_or_ethernet_with_an_address_is_a_link() {
        assert!(link(&[("lo0", "127.0.0.1"), ("en0", "192.168.1.20")]));
        assert!(link(&[("wlp2s0", "2001:db8::20")]));
        assert!(link(&[("Ethernet", "10.0.0.5")]));
    }

    #[test]
    fn real_bridges_and_a_hyper_v_external_switch_are_links() {
        assert!(link(&[("br0", "192.168.1.20")]));
        assert!(link(&[
            ("bridge0", "169.254.1.1"),
            ("vEthernet (External)", "192.168.1.20")
        ]));
    }

    #[test]
    fn virtual_bridges_and_self_assigned_addresses_are_not_links() {
        assert!(!link(&[
            ("docker0", "172.17.0.1"),
            ("veth1a2b3c", "172.17.0.9"),
            ("virbr0", "192.168.122.1"),
            ("vEthernet (WSL)", "172.20.0.1"),
            ("vEthernet (Default Switch)", "172.21.0.1"),
            ("bridge100", "192.168.64.1"),
            ("tailscale0", "100.64.0.2"),
            ("en0", "169.254.10.10"),
        ]));
    }
}
