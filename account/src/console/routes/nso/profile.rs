use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let console = ctx.console;
    let request = ctx.request;
    if path == "/api/v1/user/profile" && method == Method::GET {
        let Some(claims) = bearer(&request).and_then(|token| console.verify(token, NA_ISSUER))
        else {
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "token required",
            ));
        };
        return Some(HttpResponse::Ok().json(
            json!({"id":claims.get("sub"),"country":"","banned":false,"analytics_opted_in":false}),
        ));
    }
    None
}
