use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let console = ctx.console;
    let request = ctx.request;
    if method == Method::GET && path == "/v1/devices/vermillion-device-id" {
        return Some(HttpResponse::Ok().json(json!({
            "vermillionDeviceId":vermillion_device_id(&console, &request)
        })));
    }
    None
}