use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use tokio::net::lookup_host;
use url::Url;

use crate::{VlmError, VlmResult};

pub(super) async fn remote_addrs(
    u: &Url,
    allow_private: bool,
    connect_timeout: Duration,
) -> VlmResult<Vec<SocketAddr>> {
    if !matches!(u.scheme(), "http" | "https") || !u.username().is_empty() || u.password().is_some()
    {
        return Err(VlmError::InvalidImageInput(
            "remote URL must be safe HTTP(S)".into(),
        ));
    }
    let host = u
        .host_str()
        .ok_or_else(|| VlmError::InvalidImageInput("remote URL missing host".into()))?;
    let port = u
        .port_or_known_default()
        .ok_or_else(|| VlmError::InvalidImageInput("remote URL invalid port".into()))?;
    let a: Vec<_> = tokio::time::timeout(connect_timeout, lookup_host((host, port)))
        .await
        .map_err(|_| VlmError::InvalidImageInput("remote host resolution timed out".into()))?
        .map_err(|e| VlmError::InvalidImageInput(format!("remote host resolution failed: {e}")))?
        .collect();
    if a.is_empty() || (!allow_private && a.iter().any(|x| !global(x.ip()))) {
        return Err(VlmError::InvalidImageInput(
            "private remote URL rejected".into(),
        ));
    }
    Ok(a)
}
pub(super) fn global(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(x) => {
            let [a, b, c, _] = x.octets();
            !(x.is_private()
                || x.is_loopback()
                || x.is_link_local()
                || x.is_unspecified()
                || x.is_multicast()
                || x.is_broadcast()
                || a == 0
                || a == 100 && (64..=127).contains(&b)
                || a == 192 && ((b == 0 && matches!(c, 0 | 2)) || b == 168 || (b == 88 && c == 99))
                || a == 198 && ((b == 18 || b == 19) || (b == 51 && c == 100))
                || a == 203 && b == 0 && c == 113
                || a >= 240)
        }
        IpAddr::V6(x) => {
            {
                let s = x.segments();
                // Conservative admission: only public-unicast space, minus IANA special allocations.
                (0x2000..=0x3fff).contains(&s[0])
                    && !(s[0] == 0x3fff && s[1] & 0xf000 == 0) // 3fff::/20
                    && !(s[0] == 0x2001 && (s[1] < 0x0200 || s[1] == 0x0db8)) // 2001::/23 IETF special-purpose range, including ORCHIDv2, plus documentation
                    && s[0] != 0x2002 // 6to4
                    && !(x.is_loopback()
                    || x.is_unspecified()
                    || x.is_multicast()
                    || (s[0] == 0 && s[1] == 0 && s[2] == 0 && s[3] == 0 && s[4] == 0 && s[5] == 0)
                    || x.segments()[0] & 0xffc0 == 0xfe80
                    || x.segments()[0] & 0xfe00 == 0xfc00
                    || x.segments()[0] & 0xffc0 == 0xfec0
                    || (s[0] == 0x0100 && s[1] == 0) // 100::/64 discard-only
                    || (s[0] == 0x0064 && s[1] == 0xff9b && s[2] == 1) // 64:ff9b:1::/48
                    || s[0] == 0x2002 // 6to4
                    )
            }
        }
    }
}
