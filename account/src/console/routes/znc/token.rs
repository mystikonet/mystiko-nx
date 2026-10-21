use crate::console::routes::RouteContext;
use crate::console::*;

// i stubbed this because i dont know what its supposed to return, it didnt return anything on my nintendo captures.
pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    let method = ctx.method;
    if matches_host(&hostname, "api-lp1.znc.srv.nintendo.net")
        && method == Method::POST
        && path == "/v1/NX/getToken"
    {
        return Some(HttpResponse::Ok().json(json!({
            "status":9408,
            "errorMessage":"User not found",
            "correlationId":hex::encode(Uuid::new_v4().as_bytes())
        })));
    }
    None
}
