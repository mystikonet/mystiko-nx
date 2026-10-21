// BaaS: backend as a service
// _switch_ account server, which also communicates with the _nintendo_ account server, which are two separate things but also both are required for online play? its fucked.

pub(crate) mod application_token;
pub(crate) mod certificates;
pub(crate) mod device_account_delete;
pub(crate) mod device_snapshot;
pub(crate) mod dispatch;
pub(crate) mod federation;
pub(crate) mod friend_detail;
pub(crate) mod friend_detail_route_v2;
pub(crate) mod friend_request_detail;
pub(crate) mod friend_request_detail_route;
pub(crate) mod friend_request_send_route;
pub(crate) mod friend_requests;
pub(crate) mod friend_requests_inbox;
pub(crate) mod friend_requests_outbox;
pub(crate) mod friends;
pub(crate) mod friends_list_route;
pub(crate) mod image_download;
pub(crate) mod image_download_route;
pub(crate) mod image_upload;
pub(crate) mod image_upload_route;
pub(crate) mod login;
pub(crate) mod login_route;
pub(crate) mod lookup_users;
pub(crate) mod push_channel;
pub(crate) mod register;
pub(crate) mod relationships;
pub(crate) mod send_friend_request;
pub(crate) mod user;
pub(crate) mod user_get_patch;
pub(crate) mod users_lookup_route;
pub(crate) mod users_register_route;
pub(crate) mod users_v2;
