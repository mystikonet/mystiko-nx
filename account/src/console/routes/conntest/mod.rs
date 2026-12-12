pub(crate) mod download;
pub(crate) mod ip;
pub(crate) mod root;
pub(crate) mod time;
pub(crate) mod upload;

// couldnt think of a better place to put this
fn client_ip(request: &actix_web::HttpRequest) -> String {
    request
        .connection_info()
        .realip_remote_addr()
        .and_then(|value| value.split(',').next())
        .and_then(|value| value.trim().parse::<std::net::IpAddr>().ok())
        .or_else(|| request.peer_addr().map(|addr| addr.ip()))
        .map(|ip| ip.to_string())
        .unwrap_or_default()
}