use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(
    ctx: &RouteContext<'_>,
    caller: &Identity,
    suffix: &str,
) -> Option<HttpResponse> {
    let other_id = suffix.strip_prefix("relationships/")?;
    let other = identity_by_baas(ctx.db, other_id).await.ok().flatten();
    let (is_friend, favorite) = if let Some(other) = other {
        let is_friend = sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM friendships WHERE pid_low = LEAST($1,$2) AND pid_high = GREATEST($1,$2))")
            .bind(caller.pid).bind(other.pid).fetch_one(ctx.db).await.unwrap_or(false);
        let favorite = sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM console_friend_favorites WHERE owner_pid = $1 AND friend_pid = $2)")
            .bind(caller.pid).bind(other.pid).fetch_one(ctx.db).await.unwrap_or(false);
        (is_friend, favorite)
    } else {
        (false, false)
    };
    Some(HttpResponse::Ok().json(json!({"userId":caller.baas_user_id,"targetUserId":other_id,"sentFriendRequestIds":[],"isFavoriteFriend":favorite,"isFriend":is_friend,"isBlocking":false})))
}
