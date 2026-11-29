//! IANA RFC 6890·RFC 4193·RFC 4291·RFC 6052·RFC 5156·RFC 9637 기반 SSRF 방어 및 모델 엔드포인트 URL·IP 검증기.

use easyoffice_formats::EasyOfficeError;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};

use super::types::MAX_BASE_URL_BYTES;

const MAX_RESOLVED_ADDRS: usize = 32;

/// IANA IPv4 특수 목적 주소 레지스트리(RFC 6890/RFC 6598/RFC 3927/RFC 1918/RFC 1122/RFC 2544/RFC 5737):
/// 전역 유니캐스트 공개 주소 여부를 비트마스크로 판정한다.
#[inline]
pub fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _d] = ip.octets();
    let is_special = match a {
        0 => true,                      // 0.0.0.0/8 (RFC 1122 "this host")
        10 => true,                     // 10.0.0.0/8 (RFC 1918 사설)
        100 => (64..=127).contains(&b), // 100.64.0.0/10 (RFC 6598 CGNAT)
        127 => true,                    // 127.0.0.0/8 (RFC 1122 루프백)
        169 => b == 254,                // 169.254.0.0/16 (RFC 3927 링크-로컬/메타데이터)
        172 => (16..=31).contains(&b),  // 172.16.0.0/12 (RFC 1918 사설)
        192 => {
            (b == 0 && (c == 0 || c == 2))          // 192.0.0.0/24 (프로토콜) 및 192.0.2.0/24 (TEST-NET-1)
                || (b == 88 && c == 99)             // 192.88.99.0/24 (폐지된 6to4 애니캐스트)
                || b == 168 // 192.168.0.0/16 (RFC 1918 사설)
        }
        198 => b == 18 || b == 19 || (b == 51 && c == 100), // 198.18.0.0/15(벤치마크) 및 198.51.100.0/24(TEST-NET-2)
        203 => b == 0 && c == 113,                          // 203.0.113.0/24 (TEST-NET-3)
        224..=255 => true, // 224.0.0.0/4 멀티캐스트 및 240.0.0.0/4 예약/브로드캐스트
        _ => false,
    };
    !is_special
}

/// IANA IPv6 특수 목적 주소 레지스트리(RFC 4291·RFC 4193·RFC 3849·RFC 4380·RFC 3056·RFC 6052·RFC 5156·RFC 9637):
/// 전역 유니캐스트(`2000::/3`) 가운데 전환/문서/벤치마크/폐기 대역과 IPv4 사상 주소를 모두 제외한다.
#[inline]
pub fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    if ip.to_ipv4_mapped().is_some() {
        return false;
    }
    let segs = ip.segments();
    // Global Unicast `2000::/3` 바깥(::, ::1, ::/96, 100::/64, 64:ff9b::/96, fc00::/7 ULA, fe80::/10, ff00::/8 등) 차단.
    if (segs[0] & 0xE000) != 0x2000 {
        return false;
    }
    match (segs[0], segs[1]) {
        // IETF Protocol Assignments `2001::/23` (RFC 2928·RFC 6890): Teredo(2001::/32), PCP/TURN(2001:1::/32),
        // Benchmarking(2001:2::/48), AMT(2001:3::/32), AS112-v6(2001:4:112::/48), ORCHIDv1/v2, DET(2001:30::/28) 포함.
        (0x2001, s1) if (s1 & 0xFE00) == 0 => false,
        (0x2001, 0x0DB8) => false, // Documentation `2001:db8::/32` (RFC 3849)
        (0x2002, _) => false,      // 6to4 `2002::/16` (RFC 3056, IPv4 터널 우회 차단)
        (0x3FFF, s1) if s1 <= 0x0FFF => false, // Documentation `3fff::/20` (RFC 9637)
        _ => true,
    }
}

#[inline]
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => is_public_ipv6(v6),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedEndpoint {
    pub url: String,
    pub host: String,
    pub port: u16,
    pub path: String,
    pub is_https: bool,
    pub resolved_addrs: Vec<SocketAddr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointTarget<'a> {
    OpenAiChat {
        default_prefix: &'a str,
    },
    AnthropicMessages,
    GoogleGenerate {
        model: &'a str,
    },
    /// 같은 모델의 `streamGenerateContent`(스트림 응답).
    GoogleStream {
        model: &'a str,
    },
    ModelsList {
        default_prefix: &'a str,
    },
}

struct ParsedAuthorityUrl<'a> {
    is_https: bool,
    host: &'a str,
    is_ipv6_bracketed: bool,
    port: u16,
    has_explicit_port: bool,
    path: &'a str,
}

fn invalid_endpoint(msg: &str) -> EasyOfficeError {
    EasyOfficeError::InvalidArgument(msg.to_string())
}

fn security_endpoint(msg: &str) -> EasyOfficeError {
    EasyOfficeError::SecurityViolation(msg.to_string())
}

fn parse_port_rfc3986(raw: &str) -> Option<u16> {
    if raw.is_empty()
        || raw.len() > 5
        || raw.starts_with('0')
        || !raw.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    raw.parse::<u16>().ok().filter(|&p| p > 0)
}

fn parse_url_strict(raw: &str) -> Result<ParsedAuthorityUrl<'_>, EasyOfficeError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_BASE_URL_BYTES {
        return Err(invalid_endpoint("모델 엔드포인트 URL을 입력하세요."));
    }
    if trimmed
        .bytes()
        .any(|b| b <= 0x20 || b == 0x7F || b == b'\\')
    {
        return Err(invalid_endpoint(
            "모델 엔드포인트 URL에 허용되지 않는 문자 또는 공백이 있습니다.",
        ));
    }
    if trimmed.contains('?') || trimmed.contains('#') {
        return Err(invalid_endpoint(
            "모델 엔드포인트 URL에는 쿼리 문자열(?)이나 프래그먼트(#)를 포함할 수 없습니다.",
        ));
    }

    let (is_https, rest) = if trimmed.len() >= 8 && trimmed[..8].eq_ignore_ascii_case("https://") {
        (true, &trimmed[8..])
    } else if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("http://") {
        (false, &trimmed[7..])
    } else {
        return Err(invalid_endpoint(
            "모델 엔드포인트는 https:// 또는 허용된 로컬 http:// 주소여야 합니다.",
        ));
    };

    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return Err(invalid_endpoint("모델 엔드포인트 호스트가 비어 있습니다."));
    }
    if authority.contains('@') || authority.contains('%') {
        return Err(security_endpoint(
            "모델 엔드포인트 URL에 사용자 인증 정보(@)나 인코딩된 문자를 포함할 수 없습니다.",
        ));
    }

    let default_port = if is_https { 443 } else { 80 };
    if let Some(after_open) = authority.strip_prefix('[') {
        let Some(close_idx) = after_open.find(']') else {
            return Err(invalid_endpoint("IPv6 주소 대괄호가 올바르지 않습니다."));
        };
        let host = &after_open[..close_idx];
        let tail = &after_open[close_idx + 1..];
        let (port, has_explicit_port) = if tail.is_empty() {
            (default_port, false)
        } else if let Some(p_raw) = tail.strip_prefix(':') {
            let p = parse_port_rfc3986(p_raw)
                .ok_or_else(|| invalid_endpoint("포트 번호가 올바르지 않습니다."))?;
            (p, true)
        } else {
            return Err(invalid_endpoint(
                "모델 엔드포인트 호스트 형식이 올바르지 않습니다.",
            ));
        };
        if host.parse::<Ipv6Addr>().is_err() {
            return Err(invalid_endpoint("IPv6 주소가 올바르지 않습니다."));
        }
        Ok(ParsedAuthorityUrl {
            is_https,
            host,
            is_ipv6_bracketed: true,
            port,
            has_explicit_port,
            path,
        })
    } else {
        let (host, port, has_explicit_port) = match authority.split_once(':') {
            Some((h, p_raw)) => {
                if p_raw.contains(':') {
                    return Err(invalid_endpoint("포트 구문이 올바르지 않습니다."));
                }
                let p = parse_port_rfc3986(p_raw)
                    .ok_or_else(|| invalid_endpoint("포트 번호가 올바르지 않습니다."))?;
                (h, p, true)
            }
            None => (authority, default_port, false),
        };
        if host.is_empty() {
            return Err(invalid_endpoint("모델 엔드포인트 호스트가 비어 있습니다."));
        }
        Ok(ParsedAuthorityUrl {
            is_https,
            host,
            is_ipv6_bracketed: false,
            port,
            has_explicit_port,
            path,
        })
    }
}

fn clean_google_model_segment(raw_model: &str) -> Result<&str, EasyOfficeError> {
    let trimmed = raw_model.trim();
    let seg = trimmed.strip_prefix("models/").unwrap_or(trimmed);
    if seg.is_empty()
        || seg.len() > 128
        || seg.contains("..")
        || !seg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(security_endpoint(
            "Google 모델 ID에는 영숫자·하이픈(-)·밑줄(_)·마침표(.)만 사용할 수 있습니다.",
        ));
    }
    Ok(seg)
}

fn google_method_path(trimmed: &str, seg: &str, method: &str) -> String {
    let named = trimmed
        .strip_suffix(":streamGenerateContent")
        .or_else(|| trimmed.strip_suffix(":generateContent"));
    if let Some(base) = named {
        format!("{base}:{method}")
    } else if trimmed.is_empty() {
        format!("/v1beta/models/{seg}:{method}")
    } else if trimmed.ends_with("/models") {
        format!("{trimmed}/{seg}:{method}")
    } else {
        format!("{trimmed}/models/{seg}:{method}")
    }
}

fn resolve_target_path(
    raw_path: &str,
    target: EndpointTarget<'_>,
) -> Result<String, EasyOfficeError> {
    if raw_path.contains("..") || raw_path.contains('%') {
        return Err(security_endpoint(
            "모델 엔드포인트 경로에 상위 경로(..)나 인코딩된 문자를 포함할 수 없습니다.",
        ));
    }
    let trimmed = raw_path.trim_end_matches('/');
    let out = match target {
        EndpointTarget::OpenAiChat { default_prefix } => {
            if trimmed.ends_with("/chat/completions") {
                trimmed.to_string()
            } else if trimmed.is_empty() {
                format!("{default_prefix}/chat/completions")
            } else {
                format!("{trimmed}/chat/completions")
            }
        }
        EndpointTarget::AnthropicMessages => {
            if trimmed.ends_with("/messages") {
                trimmed.to_string()
            } else if trimmed.is_empty() {
                "/v1/messages".to_string()
            } else {
                format!("{trimmed}/messages")
            }
        }
        EndpointTarget::GoogleGenerate { model } => google_method_path(
            trimmed,
            clean_google_model_segment(model)?,
            "generateContent",
        ),
        EndpointTarget::GoogleStream { model } => google_method_path(
            trimmed,
            clean_google_model_segment(model)?,
            "streamGenerateContent",
        ),
        EndpointTarget::ModelsList { default_prefix } => {
            if trimmed.ends_with("/models") || trimmed.ends_with("/tags") {
                trimmed.to_string()
            } else if let Some(base) = trimmed
                .strip_suffix("/chat/completions")
                .or_else(|| trimmed.strip_suffix("/messages"))
            {
                format!("{base}/models")
            } else if trimmed.is_empty() {
                format!("{default_prefix}/models")
            } else {
                format!("{trimmed}/models")
            }
        }
    };
    Ok(out)
}

fn is_disallowed_internal_hostname(host: &str) -> bool {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    if lower.is_empty() {
        return true;
    }
    if lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
        || lower.ends_with(".arpa")
    {
        return true;
    }
    // 10진 정수·16진(0x)·선행 0 8진 등 비표준 IPv4 리터럴 난독화 표기 차단.
    if !lower.contains('.')
        && (lower.bytes().all(|b| b.is_ascii_digit()) || lower.starts_with("0x"))
    {
        return true;
    }
    lower.split('.').all(|seg| {
        !seg.is_empty() && (seg.bytes().all(|b| b.is_ascii_digit()) || seg.starts_with("0x"))
    })
}

pub fn validate_remote_https_endpoint(raw_url: &str) -> Result<ValidatedEndpoint, EasyOfficeError> {
    validate_remote_https_target(
        raw_url,
        EndpointTarget::OpenAiChat {
            default_prefix: "/v1",
        },
    )
}

pub fn validate_remote_https_target(
    raw_url: &str,
    target: EndpointTarget<'_>,
) -> Result<ValidatedEndpoint, EasyOfficeError> {
    let parsed = parse_url_strict(raw_url)?;
    if !parsed.is_https {
        return Err(security_endpoint(
            "원격 모델 엔드포인트는 https:// 프로토콜만 허용됩니다.",
        ));
    }

    let resolved_addrs: Vec<SocketAddr> = if parsed.is_ipv6_bracketed {
        let ip: Ipv6Addr = parsed
            .host
            .parse()
            .map_err(|_| invalid_endpoint("IPv6 주소가 올바르지 않습니다."))?;
        if !is_public_ipv6(ip) {
            return Err(security_endpoint(
                "사설·루프백 또는 내부 IPv6 대역의 모델 엔드포인트는 허용되지 않습니다.",
            ));
        }
        vec![SocketAddr::new(IpAddr::V6(ip), parsed.port)]
    } else if let Ok(ip) = parsed.host.parse::<Ipv4Addr>() {
        if !is_public_ipv4(ip) {
            return Err(security_endpoint(
                "사설·루프백 또는 내부 IPv4 대역의 모델 엔드포인트는 허용되지 않습니다.",
            ));
        }
        vec![SocketAddr::new(IpAddr::V4(ip), parsed.port)]
    } else {
        if is_disallowed_internal_hostname(parsed.host) {
            return Err(security_endpoint(
                "내부 호스트 이름 또는 비표준 IP 표기는 허용되지 않습니다.",
            ));
        }
        let clean_host = parsed.host.trim_end_matches('.');
        let iter = (clean_host, parsed.port)
            .to_socket_addrs()
            .map_err(|_| invalid_endpoint("모델 엔드포인트 호스트 이름을 확인할 수 없습니다."))?;
        let addrs: Vec<SocketAddr> = iter.take(MAX_RESOLVED_ADDRS).collect();
        if addrs.is_empty() || addrs.iter().any(|a| !is_public_ip(a.ip())) {
            return Err(security_endpoint(
                "사설·루프백 또는 내부 네트워크로 해석되는 모델 엔드포인트는 차단되었습니다.",
            ));
        }
        addrs
    };

    let path = resolve_target_path(parsed.path, target)?;
    let host_part = if parsed.is_ipv6_bracketed {
        format!("[{}]", parsed.host)
    } else {
        parsed.host.trim_end_matches('.').to_string()
    };
    let port_part = if parsed.has_explicit_port {
        format!(":{}", parsed.port)
    } else {
        String::new()
    };
    let url = format!("https://{host_part}{port_part}{path}");

    Ok(ValidatedEndpoint {
        url,
        host: parsed.host.trim_end_matches('.').to_string(),
        port: parsed.port,
        path,
        is_https: true,
        resolved_addrs,
    })
}

pub fn validate_local_http_endpoint(raw_url: &str) -> Result<ValidatedEndpoint, EasyOfficeError> {
    validate_local_http_target(
        raw_url,
        EndpointTarget::OpenAiChat {
            default_prefix: "/v1",
        },
    )
}

pub fn validate_local_http_target(
    raw_url: &str,
    target: EndpointTarget<'_>,
) -> Result<ValidatedEndpoint, EasyOfficeError> {
    let parsed = parse_url_strict(raw_url)?;
    if parsed.is_https {
        return Err(security_endpoint(
            "로컬 모델 엔드포인트(local_http)는 http:// 프로토콜만 허용됩니다.",
        ));
    }
    if !parsed.has_explicit_port {
        return Err(security_endpoint(
            "로컬 HTTP 엔드포인트에는 명시적 포트 번호(예: http://127.0.0.1:11434)가 필요합니다.",
        ));
    }

    let addr = if parsed.is_ipv6_bracketed {
        let ip: Ipv6Addr = parsed
            .host
            .parse()
            .map_err(|_| invalid_endpoint("IPv6 주소가 올바르지 않습니다."))?;
        if ip != Ipv6Addr::LOCALHOST {
            return Err(security_endpoint(
                "로컬 HTTP 엔드포인트는 http://127.0.0.1:<포트> 또는 http://[::1]:<포트>만 허용됩니다.",
            ));
        }
        SocketAddr::new(IpAddr::V6(ip), parsed.port)
    } else {
        let Ok(ip) = parsed.host.parse::<Ipv4Addr>() else {
            return Err(security_endpoint(
                "로컬 HTTP 엔드포인트는 http://127.0.0.1:<포트> 또는 http://[::1]:<포트>만 허용됩니다.",
            ));
        };
        if ip != Ipv4Addr::LOCALHOST {
            return Err(security_endpoint(
                "로컬 HTTP 엔드포인트는 http://127.0.0.1:<포트> 또는 http://[::1]:<포트>만 허용됩니다.",
            ));
        }
        SocketAddr::new(IpAddr::V4(ip), parsed.port)
    };

    let path = resolve_target_path(parsed.path, target)?;
    let host_part = if parsed.is_ipv6_bracketed {
        "[::1]"
    } else {
        "127.0.0.1"
    };
    let url = format!("http://{host_part}:{}{path}", parsed.port);

    Ok(ValidatedEndpoint {
        url,
        host: parsed.host.to_string(),
        port: parsed.port,
        path,
        is_https: false,
        resolved_addrs: vec![addr],
    })
}

pub fn validate_provider_target(
    is_local_loopback: bool,
    raw_url: &str,
    target: EndpointTarget<'_>,
) -> Result<ValidatedEndpoint, EasyOfficeError> {
    if is_local_loopback {
        validate_local_http_target(raw_url, target)
    } else {
        validate_remote_https_target(raw_url, target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_rfc6890_special_ipv4_and_allows_public_ipv4() {
        for blocked in [
            [0, 0, 0, 0],
            [0, 1, 2, 3],
            [10, 0, 0, 1],
            [100, 64, 0, 1],      // RFC 6598 CGNAT 시작
            [100, 127, 255, 254], // RFC 6598 CGNAT 끝
            [127, 0, 0, 1],
            [127, 255, 255, 254],
            [169, 254, 169, 254], // 클라우드 메타데이터 링크-로컬
            [172, 16, 0, 1],
            [172, 31, 255, 254],
            [192, 0, 0, 1],
            [192, 0, 2, 1],
            [192, 88, 99, 1],
            [192, 168, 1, 1],
            [198, 18, 0, 1],
            [198, 51, 100, 1],
            [203, 0, 113, 1],
            [224, 0, 0, 1],
            [240, 0, 0, 1],
            [255, 255, 255, 255],
        ] {
            let ip = Ipv4Addr::from(blocked);
            assert!(!is_public_ipv4(ip), "{ip} must be blocked");
            assert!(!is_public_ip(IpAddr::V4(ip)), "{ip} must be blocked");
        }
        for allowed in [
            [1, 1, 1, 1],
            [8, 8, 8, 8],
            [100, 63, 255, 255],
            [100, 128, 0, 1],
            [172, 15, 255, 255],
            [172, 32, 0, 1],
            [192, 167, 1, 1],
        ] {
            let ip = Ipv4Addr::from(allowed);
            assert!(is_public_ipv4(ip), "{ip} must be allowed");
        }
    }

    #[test]
    fn rejects_ipv4_mapped_and_special_purpose_ipv6_addresses() {
        for raw in [
            "::",
            "::1",
            "::127.0.0.1", // Deprecated IPv4-compatible IPv6
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "::ffff:10.0.0.1",
            "::ffff:100.64.0.1",
            "::ffff:192.168.1.1",
            "::ffff:8.8.8.8", // IPv4-mapped 대역 자체 차단
            "64:ff9b::127.0.0.1",
            "64:ff9b:1::10.0.0.1",
            "100::1",
            "fc00::1", // RFC 4193 ULA
            "fd12:3456:789a::1",
            "fe80::1",        // 링크-로컬
            "ff02::1",        // 멀티캐스트
            "2001::1",        // Teredo
            "2001:1::1",      // RFC 7723 IETF Protocol Assignments
            "2001:2::1",      // Benchmarking
            "2001:3::1",      // RFC 7450 AMT
            "2001:4:112::1",  // RFC 7535 AS112-v6
            "2001:10::1",     // ORCHID
            "2001:30::1",     // RFC 9374 DET
            "2001:db8::1",    // Documentation
            "2002:7f00:1::1", // 6to4 터널링된 루프백
            "3fff::1",        // RFC 9637 Documentation
        ] {
            let ip: Ipv6Addr = raw.parse().unwrap();
            assert!(!is_public_ipv6(ip), "{raw} must be blocked");
            assert!(
                validate_remote_https_endpoint(&format!("https://[{raw}]/v1")).is_err(),
                "URL with [{raw}] must be rejected"
            );
        }
        let pub_v6: Ipv6Addr = "2606:4700:4700::1111".parse().unwrap();
        assert!(is_public_ipv6(pub_v6));
        assert!(validate_remote_https_endpoint("https://[2606:4700:4700::1111]/v1").is_ok());
    }

    #[test]
    fn rejects_obfuscated_hostnames_userinfo_and_traversal() {
        for bad_url in [
            "http://api.openai.com/v1",
            "https://user:pass@api.openai.com/v1",
            "https://localhost/v1",
            "https://sub.localhost/v1",
            "https://metadata.internal/v1",
            "https://2130706433/v1",
            "https://0x7f000001/v1",
            "https://0x7f.1/v1",
            "https://0177.0.0.1/v1",
            "https://100.64.0.1/v1",
            "https://169.254.169.254/v1",
            "https://1.1.1.1/v1/../admin",
            "https://1.1.1.1/v1%2fchat",
            "https://1.1.1.1/v1?x=1",
        ] {
            assert!(
                validate_remote_https_endpoint(bad_url).is_err(),
                "expected SSRF guard to reject {bad_url}"
            );
        }
    }

    #[test]
    fn local_http_requires_explicit_port_and_exact_loopback() {
        assert!(validate_local_http_endpoint("http://127.0.0.1/v1").is_err());
        assert!(validate_local_http_endpoint("http://127.0.0.2:11434/v1").is_err());
        assert!(validate_local_http_endpoint("https://127.0.0.1:11434/v1").is_err());
        assert!(validate_local_http_endpoint("http://127.0.0.1:11434/v1").is_ok());
        assert!(validate_local_http_endpoint("http://[::1]:11434/v1").is_ok());
    }
}
