use super::*;

fn public_http_client_allowed(app: &App) -> bool {
    !app.public_listener || app.allow_public_http_client
}

fn official_submission_route(method: &axum::http::Method, path: &str) -> bool {
    if method == axum::http::Method::POST && path == "/v1/tasks" {
        return true;
    }
    let parts: Vec<_> = path.split('/').collect();
    if parts.len() < 2 || parts[1] != "v1" || parts[2] != "tasks" || parts[3].is_empty() {
        return false;
    }
    method == axum::http::Method::PUT
        && parts.len() == 6
        && parts[4] == "uploads"
        && !parts[5].is_empty()
}

pub(crate) async fn official_submission_policy(
    State(app): State<App>,
    request: axum::http::Request<Body>,
    next: Next,
) -> Response {
    if !official_submission_route(request.method(), request.uri().path())
        || public_http_client_allowed(&app)
    {
        return next.run(request).await;
    }
    rejected(&app.events, PUBLIC_CLIENT_DISABLED);
    crate::official_api::wire::WireError::new(
        StatusCode::BAD_REQUEST,
        "public_policy",
        PUBLIC_CLIENT_DISABLED,
        None,
    )
    .into_response()
}

pub(crate) struct PublicPostPolicy;
impl FromRequestParts<App> for PublicPostPolicy {
    type Rejection = Response;

    async fn from_request_parts(
        _: &mut axum::http::request::Parts,
        app: &App,
    ) -> Result<Self, Self::Rejection> {
        if !public_http_client_allowed(app) {
            rejected(&app.events, PUBLIC_CLIENT_DISABLED);
            return Err(error(StatusCode::BAD_REQUEST, PUBLIC_CLIENT_DISABLED));
        }
        Ok(Self)
    }
}
pub(crate) struct RequestAuthority(pub(crate) String);
pub(crate) fn parse_request_authority(raw: &str) -> Option<(String, Option<u16>)> {
    raw.parse::<axum::http::uri::Authority>().ok()?;
    if raw.is_empty() || raw.contains(['@', '/', '?', '#', ',']) {
        return None;
    }
    let (host, port) = if let Some(rest) = raw.strip_prefix('[') {
        let (host, rest) = rest.split_once(']')?;
        host.parse::<std::net::Ipv6Addr>().ok()?;
        if rest.is_empty() {
            (host, None)
        } else {
            (host, Some(rest.strip_prefix(':')?))
        }
    } else {
        let mut parts = raw.split(':');
        let host = parts.next()?;
        if host.is_empty() || host.contains(['[', ']']) {
            return None;
        }
        (host, parts.next())
    };
    if raw.starts_with('[') && raw.matches(']').count() != 1
        || (!raw.starts_with('[') && raw.matches(':').count() > 1)
    {
        return None;
    }
    let port = match port {
        Some(port) if !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()) => {
            Some(port.parse().ok()?)
        }
        Some(_) => return None,
        None => None,
    };
    Some((host.into(), port))
}
pub(crate) fn request_authority(parts: &axum::http::request::Parts) -> Option<String> {
    fn parse(value: &axum::http::HeaderValue) -> Option<(String, Option<u16>)> {
        parse_request_authority(value.to_str().ok()?)
    }
    let hosts: Vec<_> = parts.headers.get_all(header::HOST).iter().collect();
    match (parts.uri.scheme(), parts.uri.authority()) {
        (None, None) if hosts.len() == 1 => hosts[0]
            .to_str()
            .ok()
            .and_then(|value| parse_request_authority(value).map(|_| value.to_owned())),
        (Some(scheme), Some(uri_authority)) if scheme == "http" && hosts.len() <= 1 => {
            let uri = parse_request_authority(uri_authority.as_str())?;
            if let Some(host) = hosts.first() {
                let host = parse(host)?;
                if !host.0.eq_ignore_ascii_case(&uri.0) || host.1 != uri.1 {
                    return None;
                }
            }
            Some(uri_authority.to_string())
        }
        _ => None,
    }
}
impl FromRequestParts<App> for RequestAuthority {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        app: &App,
    ) -> Result<Self, Self::Rejection> {
        fn invalid() -> Response {
            error(StatusCode::BAD_REQUEST, "invalid request authority")
        }
        Ok(Self(request_authority(parts).ok_or_else(|| {
            rejected(&app.events, "invalid request authority");
            invalid()
        })?))
    }
}
