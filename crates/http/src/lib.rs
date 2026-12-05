//! Loopback HTTP/1.1 (`packages/core/Sources/HTTP`), shared infrastructure (ADR-0011): only
//! adapters and `engine` use it. [`HttpServer`] serves one async handler, or an axum router: the
//! fake driver in the driver client's tests and the MCP endpoint in `agent-tools`. The driver API
//! itself is served inside `CrampetDriver`, in Swift.

mod message;
mod server;

pub use message::{HttpRequest, HttpResponse};
pub use server::{Handler, HttpServer};

/// The router type [`HttpServer::serving`] takes.
pub use axum::Router;
