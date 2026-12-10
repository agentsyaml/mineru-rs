use super::super::SubmitResponse;
use reqwest::redirect::Policy;

pub struct OriginFingerprint {
    pub(super) parsed: url::Url,
    pub(super) request_port: Option<String>,
}

#[derive(Clone, Copy)]
pub struct RawAuthority<'a> {
    pub(super) has_userinfo: bool,
    explicit_port: Option<&'a str>,
}

pub fn raw_authority(value: &str) -> Option<RawAuthority<'_>> {
    let authority = value.split_once("://")?.1.split(['/', '?', '#']).next()?;
    if authority.is_empty() {
        return None;
    }
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host_port)| host_port);
    let explicit_port = if host_port.starts_with('[') {
        let closing_bracket = host_port.find(']')?;
        host_port[closing_bracket + 1..].strip_prefix(':')
    } else {
        host_port.rsplit_once(':').map(|(_, port)| port)
    };
    Some(RawAuthority {
        has_userinfo: authority.contains('@'),
        explicit_port,
    })
}

pub fn redirect_policy(origin: url::Url) -> Policy {
    Policy::custom(move |attempt| {
        let target = attempt.url();
        if has_userinfo(target) || !same_origin(&origin, target) {
            attempt.error("cross-origin redirect blocked")
        } else if attempt.previous().len() > 20 {
            attempt.error("too many redirects")
        } else {
            attempt.follow()
        }
    })
}

pub fn has_userinfo(url: &url::Url) -> bool {
    !url.username().is_empty()
        || url.password().is_some()
        || raw_authority(url.as_str()).is_some_and(|authority| authority.has_userinfo)
}

pub fn validate_task_url(base: &url::Url, value: &str, name: &str) -> Result<url::Url, String> {
    let url = parse_task_url(value, name)?;
    if !same_origin(base, &url) {
        return Err(invalid_task_url(name));
    }
    Ok(url)
}

pub fn parse_task_url(value: &str, name: &str) -> Result<url::Url, String> {
    let authority = raw_authority(value).ok_or_else(|| invalid_task_url(name))?;
    let url = url::Url::parse(value).map_err(|_| invalid_task_url(name))?;
    if authority.has_userinfo || !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return Err(invalid_task_url(name));
    }
    Ok(url)
}

pub fn invalid_task_url(name: &str) -> String {
    format!("invalid submission payload: {name} must be an absolute same-origin URL")
}

pub fn canonicalize_submit_response(
    origin: &OriginFingerprint,
    mut response: SubmitResponse,
) -> Result<SubmitResponse, String> {
    response.status_url =
        canonicalize_submitted_task_url(origin, &response.status_url, "status_url")?;
    response.result_url =
        canonicalize_submitted_task_url(origin, &response.result_url, "result_url")?;
    Ok(response)
}

pub fn canonicalize_submitted_task_url(
    origin: &OriginFingerprint,
    value: &str,
    name: &str,
) -> Result<String, String> {
    let url = parse_task_url(value, name)?;
    if same_origin(&origin.parsed, &url) {
        return Ok(value.to_owned());
    }
    let returned_port = raw_authority(value).and_then(|authority| authority.explicit_port);
    if origin.parsed.scheme() != "https"
        || url.scheme() != "http"
        || origin.parsed.host() != url.host()
        || origin.request_port.as_deref() != returned_port
    {
        return Err(invalid_task_url(name));
    }
    let scheme_end = value.find(':').ok_or_else(|| invalid_task_url(name))?;
    let upgraded = format!("https{}", &value[scheme_end..]);
    let upgraded_url = parse_task_url(&upgraded, name)?;
    if !same_origin(&origin.parsed, &upgraded_url) {
        return Err(invalid_task_url(name));
    }
    Ok(upgraded)
}

pub fn same_origin(base: &url::Url, url: &url::Url) -> bool {
    url.scheme() == base.scheme()
        && url.host() == base.host()
        && url.port_or_known_default() == base.port_or_known_default()
}
