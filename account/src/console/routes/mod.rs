pub(crate) struct RouteContext<'a> {
    pub(crate) hostname: &'a str,
    pub(crate) path: &'a str,
    pub(crate) method: &'a actix_web::http::Method,
    pub(crate) db: &'a sqlx::PgPool,
    pub(crate) console: &'a super::ConsoleState,
    pub(crate) request: &'a actix_web::HttpRequest,
    pub(crate) body: &'a [u8],
}

pub(crate) mod baas;
pub(crate) mod bcat;
pub(crate) mod beach;
pub(crate) mod bvc;
pub(crate) mod capi;
pub(crate) mod conntest;
pub(crate) mod dispatch;
pub(crate) mod five;
pub(crate) mod na;
pub(crate) mod nso;
pub(crate) mod penne;
pub(crate) mod pushmo;
pub(crate) mod savanna;
pub(crate) mod tabiji;
pub(crate) mod v1;
pub(crate) mod vermillion;
pub(crate) mod znc;