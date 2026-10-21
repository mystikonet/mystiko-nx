use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let now = Utc::now().timestamp();
    let frontline = "fro-3.hac.lp1.penne.srv.nintendo.net";
    if method == Method::POST && path == "/v1/login_tickets" {
        let mut bytes = [0_u8; 116];
        OsRng.fill_bytes(&mut bytes);
        return Some(HttpResponse::Ok().json(json!({
            "expires_at":now+345600,
            "frontline_fqdn":frontline,
            "issued_at":now,
            "persistent_connection_params_simple":penne_connection_params(),
            "ticket":URL_SAFE.encode(bytes)
        })));
    }
    None
}
