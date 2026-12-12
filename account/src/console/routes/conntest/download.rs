use crate::console::routes::RouteContext;
use crate::console::*;
use futures_util::stream;

const CHUNK_SIZE: usize = 64 * 1024;
const CHUNK_COUNT: usize = 480;
const FILE_SIZE: usize = CHUNK_SIZE * CHUNK_COUNT;

// random bs
pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    if [
        "ctest-dl-lp1.cdn.nintendo.net",
        "ctest-dl.p01.lp1.ctest.srv.nintendo.net",
    ]
    .iter()
    .any(|name| matches_host(ctx.hostname, name))
        && ctx.method == Method::GET
        && ctx.path == "/30m"
    {
        let requested_range = ctx.request.headers().get("Range");
        let range = requested_range
            .and_then(|value| value.to_str().ok())
            .and_then(parse_range);
        if requested_range.is_some() && range.is_none() {
            return Some(
                HttpResponse::RangeNotSatisfiable()
                    .insert_header(("Content-Range", format!("bytes */{FILE_SIZE}")))
                    .finish(),
            );
        }
        let (start, end) = range.unwrap_or((0, FILE_SIZE - 1));
        let length = end - start + 1;
        let chunks = stream::unfold(start, move |position| async move {
            if position > end {
                return None;
            }
            let block = position / CHUNK_SIZE;
            let offset = position % CHUNK_SIZE;
            let count = (CHUNK_SIZE - offset).min(end - position + 1);
            let mut state = (block as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15);
            let mut bytes = vec![0; CHUNK_SIZE];
            for byte in &mut bytes {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                *byte = (state >> 24) as u8;
            }
            let data = web::Bytes::from(bytes).slice(offset..offset + count);
            Some((Ok::<_, actix_web::Error>(data), position + count))
        });
        let mut response = HttpResponse::build(if range.is_some() {
            actix_web::http::StatusCode::PARTIAL_CONTENT
        } else {
            actix_web::http::StatusCode::OK
        });
        response.insert_header(("Accept-Ranges", "bytes"));
        response.insert_header(("Content-Length", length.to_string()));
        response.insert_header(("Pragma", "no-cache"));
        if range.is_some() {
            response.insert_header(("Content-Range", format!("bytes {start}-{end}/{FILE_SIZE}")));
        }
        return Some(response.content_type("text/plain").streaming(chunks));
    }
    None
}

fn parse_range(value: &str) -> Option<(usize, usize)> {
    let (start, end) = value.strip_prefix("bytes=")?.split_once('-')?;
    if end.contains(',') {
        return None;
    }
    if start.is_empty() {
        let length = end.parse::<usize>().ok()?.min(FILE_SIZE);
        return (length > 0).then_some((FILE_SIZE - length, FILE_SIZE - 1));
    }
    let end = if end.is_empty() {
        FILE_SIZE - 1
    } else {
        end.parse::<usize>().ok()?.min(FILE_SIZE - 1)
    };
    let start = start.parse::<usize>().ok()?;
    (start <= end && start < FILE_SIZE).then_some((start, end))
}