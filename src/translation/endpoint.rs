use thiserror::Error;
use url::{Host, Url};

use crate::settings::Protocol;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum EndpointError {
    #[error("基础网址必须是有效的绝对网址")]
    InvalidUrl,
    #[error("服务商需使用 HTTPS，本机回环地址可使用 HTTP")]
    Transport,
    #[error("基础网址不能包含用户信息、查询参数或片段")]
    ExtraParts,
    #[error("完整端点与所选接口类型不一致")]
    WrongProtocol,
}

/// Accept a provider's base path or its complete endpoint.
pub fn resolve(value: &str, protocol: Protocol) -> Result<Url, EndpointError> {
    let value = value.trim();
    if value.chars().any(char::is_control) {
        return Err(EndpointError::InvalidUrl);
    }
    let mut url = Url::parse(value).map_err(|_| EndpointError::InvalidUrl)?;
    match url.scheme() {
        "https" => {}
        "http" if is_loopback(&url) => {}
        _ => return Err(EndpointError::Transport),
    }
    if url.host().is_none() {
        return Err(EndpointError::InvalidUrl);
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(EndpointError::ExtraParts);
    }

    let path = url.path().trim_end_matches('/');
    let (suffix, incompatible) = match protocol {
        Protocol::Responses => ("/responses", "/chat/completions"),
        Protocol::ChatCompletions => ("/chat/completions", "/responses"),
    };
    if path.ends_with(incompatible) {
        return Err(EndpointError::WrongProtocol);
    }
    let path = if path.ends_with(suffix) {
        path.to_owned()
    } else {
        format!("{path}{suffix}")
    };
    url.set_path(&path);
    Ok(url)
}

pub(super) fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        None => false,
    }
}
