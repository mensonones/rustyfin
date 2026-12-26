//! Quem está pedindo, além do IP: de que nome o navegador acha que está falando (`Host`) e de que página veio o pedido
//! (`Origin`). O IP de rede local não basta quando nenhuma senha é exigida: um site aberto no navegador de alguém da casa
//! faz o pedido a partir da rede local (CORS liberado), ou aponta o próprio domínio para o IP do servidor (DNS rebinding).
//!
//! Só navegadores mandam `Origin` e só eles são o alvo desses dois ataques: clientes sem esses cabeçalhos passam.

use axum::http::{header, HeaderMap, Uri};
use std::net::IpAddr;

/// Sufixos que não existem no DNS público, logo ninguém de fora consegue apontar um deles para o servidor.
const SUFIXOS_LOCAIS: [&str; 5] = [".localhost", ".local", ".lan", ".home.arpa", ".internal"];

/// `nome:porta`, `[::1]:porta` ou só o nome → o nome.
fn nome_do_host(autoridade: &str) -> &str {
    if let Some(resto) = autoridade.strip_prefix('[') {
        return resto.split(']').next().unwrap_or_default();
    }
    match autoridade.split_once(':') {
        Some((nome, porta)) if !porta.contains(':') => nome,
        _ => autoridade,
    }
}

/// `esquema://autoridade[/...]` → a autoridade.
fn autoridade_da_url(url: &str) -> Option<&str> {
    let (_, resto) = url.split_once("://")?;
    resto.split('/').next().filter(|a| !a.is_empty())
}

/// IP, `localhost`, nome sem ponto (o do computador na rede) ou um sufixo reservado à rede local.
fn nome_local(nome: &str) -> bool {
    let nome = nome.trim_end_matches('.').to_ascii_lowercase();
    nome.parse::<IpAddr>().is_ok()
        || (!nome.is_empty() && !nome.contains('.'))
        || SUFIXOS_LOCAIS.iter().any(|s| nome.ends_with(s))
}

fn autoridade<'a>(cabecalhos: &'a HeaderMap, uri: &'a Uri) -> Option<&'a str> {
    match cabecalhos.get(header::HOST) {
        Some(h) => Some(h.to_str().unwrap_or_default()),
        None => uri.authority().map(axum::http::uri::Authority::as_str),
    }
}

/// O `Host` é um endereço que um site de fora não consegue falsificar (ou é o de `RUSTYFIN_PUBLIC_URL`).
/// Sem `Host` não há navegador no caminho.
pub fn host_local(cabecalhos: &HeaderMap, uri: &Uri, url_publica: Option<&str>) -> bool {
    let Some(host) = autoridade(cabecalhos, uri) else { return true };
    nome_local(nome_do_host(host))
        || url_publica
            .and_then(autoridade_da_url)
            .is_some_and(|p| nome_do_host(p).eq_ignore_ascii_case(nome_do_host(host)))
}

/// Sem `Origin`, ou o `Origin` é o próprio servidor (o `Host` do pedido ou `RUSTYFIN_PUBLIC_URL`).
pub fn mesma_origem(cabecalhos: &HeaderMap, uri: &Uri, url_publica: Option<&str>) -> bool {
    let Some(origem) = cabecalhos.get(header::ORIGIN) else { return true };
    let Some(origem) = origem.to_str().ok().and_then(autoridade_da_url) else { return false };
    autoridade(cabecalhos, uri).is_some_and(|h| h.eq_ignore_ascii_case(origem))
        || url_publica.and_then(autoridade_da_url).is_some_and(|p| p.eq_ignore_ascii_case(origem))
}

/// O pedido veio de uma página da web pública. Apps de TV e nativos mandam `null`, `file://`, `app://` ou `localhost`.
pub fn origem_publica(cabecalhos: &HeaderMap, url_publica: Option<&str>) -> bool {
    let Some(origem) = cabecalhos.get(header::ORIGIN).and_then(|o| o.to_str().ok()) else { return false };
    if !origem.starts_with("http://") && !origem.starts_with("https://") {
        return false;
    }
    let Some(origem) = autoridade_da_url(origem) else { return false };
    !nome_local(nome_do_host(origem))
        && !url_publica.and_then(autoridade_da_url).is_some_and(|p| p.eq_ignore_ascii_case(origem))
}

/// A própria máquina (também na forma IPv4 mapeada em IPv6).
pub fn mesma_maquina(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or_else(|| v6.is_loopback(), |v4| v4.is_loopback()),
        IpAddr::V4(v4) => v4.is_loopback(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn com(pares: &[(header::HeaderName, &str)]) -> HeaderMap {
        pares.iter().map(|(k, v)| (k.clone(), v.parse().unwrap())).collect()
    }

    #[test]
    fn so_nomes_da_rede_local_passam_no_host() {
        let uri = Uri::from_static("/admin");
        for host in ["192.168.1.5:8097", "[::1]:8097", "localhost", "meu-pc:8097", "nas.local", "casa.home.arpa"] {
            assert!(host_local(&com(&[(header::HOST, host)]), &uri, None), "{host}");
        }
        for host in ["evil.example", "192.168.1.5.nip.io:8097", ""] {
            assert!(!host_local(&com(&[(header::HOST, host)]), &uri, None), "{host:?}");
        }
        let media = com(&[(header::HOST, "media.example.com")]);
        assert!(host_local(&media, &uri, Some("https://media.example.com/")));
    }

    #[test]
    fn a_origem_precisa_ser_o_proprio_servidor() {
        let uri = Uri::from_static("/admin");
        let pedir = |origem| com(&[(header::HOST, "192.168.1.5:8097"), (header::ORIGIN, origem)]);
        assert!(mesma_origem(&pedir("http://192.168.1.5:8097"), &uri, None));
        for origem in ["https://evil.example", "null", "http://192.168.1.5:3000"] {
            assert!(!mesma_origem(&pedir(origem), &uri, None), "{origem}");
        }
        assert!(origem_publica(&pedir("https://evil.example"), None));
        for origem in ["null", "file://", "http://localhost", "http://192.168.1.9"] {
            assert!(!origem_publica(&pedir(origem), None), "{origem}");
        }
    }
}
