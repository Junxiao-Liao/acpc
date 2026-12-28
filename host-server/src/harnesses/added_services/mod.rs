mod own_provider_routes;
pub(super) mod own_providers;
mod web_service_routes;
pub(super) mod web_services;

pub(super) use own_provider_routes::routes as own_provider_routes;
pub(super) use web_service_routes::routes as web_service_routes;
