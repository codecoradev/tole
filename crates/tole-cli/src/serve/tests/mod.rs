//! Unit tests of the serve routes.

#[path = "../../../tests/unit/serve_route_approvals_tests.rs"]
mod approvals;
mod care;
#[path = "../../../tests/unit/serve_route_connection_tests.rs"]
mod connection;
#[path = "../../../tests/unit/serve_route_missions_tests.rs"]
mod missions;
#[path = "../../../tests/unit/serve_route_models_tests.rs"]
mod models;
#[path = "../../../tests/unit/serve_route_profiles_tests.rs"]
mod profiles;
#[path = "../../../tests/unit/serve_route_sessions_tests.rs"]
mod sessions;
#[path = "../../../tests/unit/serve_route_support.rs"]
pub(super) mod support;
