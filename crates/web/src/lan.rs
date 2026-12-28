//! The local network: which address the panel has, and who may talk to it.

use std::net::{Ipv4Addr, UdpSocket};

/// An address of this computer in a private network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Net {
    pub ip: Ipv4Addr,
    pub mask: Ipv4Addr,
    /// As the system calls the network card.
    pub card: String,
}

impl Net {
    /// Only a neighbor in the same private network, or this computer. What a
    /// router lets in from outside keeps its public address and stays out.
    pub fn lets_in(&self, peer: Ipv4Addr) -> bool {
        let of_net = |ip: Ipv4Addr| ip.to_bits() & self.mask.to_bits();
        // A mask of nothing would let in everyone.
        peer == self.ip || self.mask.to_bits() != 0 && is_local(peer) && of_net(peer) == of_net(self.ip)
    }
}

/// Addresses that never go out into the internet.
pub fn is_local(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local() || ip.is_loopback()
}

/// The private networks this computer is in, the one to the router first.
pub fn nets() -> Vec<Net> {
    // To look at the page where there is no network. A release has not this.
    #[cfg(debug_assertions)]
    if std::env::var_os("FLAIRX_WEB_HERE").is_some() {
        return vec![Net { ip: Ipv4Addr::LOCALHOST, mask: Ipv4Addr::new(255, 0, 0, 0), card: "lo".into() }];
    }
    let all = if_addrs::get_if_addrs().unwrap_or_else(|e| {
        log::warn!("network cards: {e}");
        Vec::new()
    });
    let mut nets: Vec<Net> = all
        .into_iter()
        .filter_map(|card| match card.addr {
            if_addrs::IfAddr::V4(a) if is_local(a.ip) && !a.ip.is_loopback() => {
                Some(Net { ip: a.ip, mask: a.netmask, card: card.name })
            }
            _ => None,
        })
        .collect();
    let main = to_the_router();
    nets.sort_by_key(|n| (Some(n.ip) != main, n.ip.is_link_local(), n.ip));
    nets
}

/// Asks the system which address it would send from. Nothing is sent.
fn to_the_router() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // An address for documentation, which nobody has.
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) => Some(ip),
        std::net::IpAddr::V6(_) => None,
    }
}

/// The name of this computer in the local network, which phones know, too.
pub fn host() -> Option<String> {
    let name = if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok()
    } else {
        std::fs::read_to_string("/proc/sys/kernel/hostname").ok()
    };
    let name = name?.trim().split('.').next()?.to_ascii_lowercase();
    let good = (1..=63).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    (good && name != "localhost").then(|| format!("{name}.local"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_neighbors_come_in() {
        let net = |ip: [u8; 4], mask: [u8; 4]| Net { ip: ip.into(), mask: mask.into(), card: String::new() };
        let home = net([192, 168, 1, 10], [255, 255, 255, 0]);
        assert!(home.lets_in([192, 168, 1, 77].into()) && home.lets_in(home.ip));
        for other in [[192, 168, 2, 77], [10, 0, 0, 1], [8, 8, 8, 8], [100, 64, 0, 1], [127, 0, 0, 1]] {
            assert!(!home.lets_in(other.into()), "{other:?}");
        }
        // Nothing is wide open, whatever the system says of the network.
        assert!(!net([10, 0, 0, 2], [0, 0, 0, 0]).lets_in([10, 0, 0, 3].into()));
        assert!(!net([172, 16, 0, 2], [128, 0, 0, 0]).lets_in([172, 200, 0, 3].into()));
        assert!(nets().iter().all(|n| is_local(n.ip)));
    }
}
