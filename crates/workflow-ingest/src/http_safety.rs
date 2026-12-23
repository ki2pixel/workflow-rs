//! Garde-fous HTTP partagés par le téléchargeur et le client d'emails.
//!
//! Les deux clients interrogent des services externes : ils appliquent le même
//! filtre anti-SSRF (résolveur DNS public uniquement, validation des IP
//! littérales) et la même politique de redirections bornée.

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

/// Résolveur qui refuse les cibles loopback, privées, link-local et
/// multicast. Il protège les clients contre une URL compromise (SSRF), y
/// compris après redirection.
#[derive(Debug)]
pub(crate) struct PublicOnlyResolver;

impl Resolve for PublicOnlyResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let host = name.as_str().to_string();
            let resolved = tokio::net::lookup_host((host.as_str(), 0)).await?;
            let addresses: Vec<SocketAddr> = resolved
                .filter(|address| is_public_ip(address.ip()))
                .collect();
            if addresses.is_empty() {
                let error: Box<dyn std::error::Error + Send + Sync> = Box::new(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!("adresse non publique refusée pour {host}"),
                ));
                return Err(error);
            }
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

pub(crate) fn is_public_ip(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_ipv4(address),
        IpAddr::V6(address) => {
            if let Some(mapped) = address.to_ipv4_mapped() {
                return is_public_ipv4(mapped);
            }
            !(address.is_loopback()
                || address.is_unspecified()
                || address.is_multicast()
                || address.is_unique_local()
                || address.is_unicast_link_local())
        }
    }
}

pub(crate) fn is_public_ipv4(address: Ipv4Addr) -> bool {
    let octets = address.octets();
    let cgnat = octets[0] == 100 && (octets[1] & 0xc0) == 64;
    !(address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_broadcast()
        || address.is_documentation()
        || address.is_unspecified()
        || address.is_multicast()
        || octets[0] == 0
        || cgnat)
}

/// Refuse une URL dont l'hôte est une IP littérale non publique.
///
/// `PublicOnlyResolver` ne voit que les noms de domaine : hyper se connecte
/// directement à une IP littérale sans passer par le résolveur DNS. Cette
/// validation couvre donc l'URL initiale et chaque cible de redirection.
pub(crate) fn validate_url_host(
    url: &reqwest::Url,
    allow_private: bool,
) -> std::result::Result<(), io::Error> {
    if allow_private {
        return Ok(());
    }
    match url.host() {
        Some(url::Host::Ipv4(ip)) if !is_public_ipv4(ip) => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("IP littérale non publique refusée: {ip}"),
        )),
        Some(url::Host::Ipv6(ip)) if !is_public_ip(IpAddr::V6(ip)) => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("IPv6 littérale non publique refusée: {ip}"),
        )),
        Some(_) => Ok(()),
        None => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "hôte absent de l'URL",
        )),
    }
}

pub(crate) fn validate_request_url(
    raw_url: &str,
    allow_private: bool,
) -> std::result::Result<(), io::Error> {
    let url = reqwest::Url::parse(raw_url).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("URL invalide: {error}"),
        )
    })?;
    validate_url_host(&url, allow_private)
}

/// Politique de redirection bornée qui réapplique le filtre anti-SSRF à
/// chaque saut. `previous()` inclut l'URL initiale : `> 3` autorise donc
/// exactement trois redirections, comme l'ancien `Policy::limited(3)`.
pub(crate) fn redirect_policy(allow_private: bool) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() > 3 {
            return attempt.error(io::Error::new(
                io::ErrorKind::TooManyLinks,
                "plus de trois redirections",
            ));
        }
        match validate_url_host(attempt.url(), allow_private) {
            Ok(()) => attempt.follow(),
            Err(error) => attempt.error(error),
        }
    })
}
