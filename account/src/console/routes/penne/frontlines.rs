use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let now = Utc::now().timestamp();
    // switch started crying with fro-3 for some reason
    let frontline = "fro-4.hac.lp1.penne.srv.nintendo.net";
    if method == Method::GET && path == "/v1/frontlines" {
        eprintln!(
            "penne-val frontlines returned frontline={} current_time={}",
            frontline, now
        );
        return Some(HttpResponse::Ok().json(json!({
            "current_time":now,
            "frontline_fqdn":frontline,
            "persistent_connection_params_simple":penne_connection_params()
        })));
    }
    None
}
