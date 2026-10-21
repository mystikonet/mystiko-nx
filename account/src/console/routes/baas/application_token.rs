use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let console = ctx.console;
    if path == "/1.0.0/application/token" && method == Method::POST {
        let now = Utc::now().timestamp();
        let issuer = baas_issuer();
        let token = console.sign(&console.baas_app_kid,&format!("{issuer}/1.0.0/internal_certificates"),json!({"iss":issuer,"aud":BAAS_AUDIENCE,"sub":BAAS_AUDIENCE,"typ":"token","bs:grt":1,"iat":now-600,"exp":now+10800,"jti":Uuid::new_v4()}));
        return Some(
            HttpResponse::Ok()
                .json(json!({"accessToken":token,"tokenType":"Bearer","expiresIn":10800})),
        );
    }
    None
}
