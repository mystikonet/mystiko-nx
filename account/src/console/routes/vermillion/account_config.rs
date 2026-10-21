use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    if method == Method::GET && path == "/v1/accounts/config" {
        let payload = json!({
            "version":{"major":1,"minor":1,"micro":0},
            "online_license":{"is_available":true},
            "activity":{"has_received_guidance":true,"has_inserted":true,"has_transferred_to_vphym":true},
            "disabled_content":{"content_meta_ids":[]},
            "hidden_key":{"application_ids":[]}
        });
        return Some(
            HttpResponse::Ok().json(json!({"payload":STANDARD.encode(payload.to_string())})),
        );
    }
    None
}
