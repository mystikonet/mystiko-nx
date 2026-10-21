use crate::console::*;

// pretty sure this is used for live notifications, i don't know how it works right now though so i just stubbed it.
pub(crate) async fn fro_stream(request: HttpRequest, payload: web::Payload) -> HttpResponse {
    let hostname = host(&request);
    if request.method() != Method::POST
        || !hostname.starts_with("fro-")
        || !(hostname.ends_with(".hac.lp1.penne.srv.nintendo.net")
            || hostname.ends_with(".hac.lp1.penne.srv.mystiko.ink"))
    {
        return json_error(actix_web::http::StatusCode::NOT_FOUND, "route not found");
    }
    eprintln!(
        "penne-fro accepted host={} protocol_version={}",
        hostname,
        request
            .headers()
            .get("X-Protocol-Version")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
    );
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(30));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let stream = futures_util::stream::unfold(
        (payload, interval, true),
        |(mut payload, mut interval, mut body_open)| async move {
            loop {
                tokio::select! {
                    _ = interval.tick() => {
                        return Some((Ok::<_, std::io::Error>(web::Bytes::new()), (payload, interval, body_open)));
                    }
                    chunk = payload.next(), if body_open => {
                        match chunk {
                            Some(Ok(_)) => {}
                            Some(Err(_)) => return None,
                            None => body_open = false,
                        }
                    }
                }
            }
        },
    );
    HttpResponse::Ok()
        .insert_header(("X-Accel-Buffering", "no"))
        .content_type("application/octet-stream")
        .streaming(stream)
}
