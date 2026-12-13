//! Wayforge Axum REST API library.

pub mod error;
pub mod models;
pub mod overpass;
pub mod routes;
pub mod state;

pub use routes::build_router;
pub use state::AppState;
