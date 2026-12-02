//! The Lodestash engine — the one service that owns the catalog (v2 spec §3–§4, ADR-0021).
//!
//! [`Engine`] is the handle: it takes the catalog's lock, runs the one writer thread (which
//! creates and migrates the catalog), keeps the read model current with the catalog generation,
//! and publishes changes. Everything else the application *does* that is not drawing or serving
//! lives here too: configuration, the model manager, the scan/persist loop, the identify drains
//! (absorbed from `lodestash-app`, v2 plan Task 2.2) and media generation. The desktop shell and
//! the HTTP API are adapters over it; nothing here may depend on a UI framework or an HTTP server.

pub mod about;
pub mod appraise;
pub mod audio;
pub mod changes;
pub mod config;
pub mod config_store;
pub mod egress;
mod engine;
pub mod grid;
pub mod jobs;
pub mod mcp_server;
pub mod media;
pub mod models;
pub mod ops;
pub mod pace;
pub mod paths;
pub mod persist;
pub mod read_sql;
pub mod recycle;
pub mod sandbox;
pub mod scan;
pub mod secrets;
pub mod storage;
pub mod throughput;
pub mod thumbs;
pub mod types;
pub mod writer;
pub mod written;

pub use about::AppShell;
pub use changes::{ChangedEvent, Origin};
pub use config_store::ConfigStore;
pub use engine::{
    BackupOffer, CatalogDamage, Engine, EngineConfig, EngineReport, EngineStatus, ReadError,
    START_UP_BOUND,
};
/// The operation catalog and its wire types, as the engine implements them — so a shell that
/// calls the engine's operations names their inputs without a dependency of its own.
pub use lodestash_protocol as protocol;
pub use mcp_server::{McpLaunch, RestartPolicy};
/// What a [`Engine::subscribe`] receiver answers when it fell behind or the engine is gone.
pub use tokio::sync::broadcast::error::RecvError as ChangeRecvError;
pub use writer::{IdentifySet, Op, WriteError, WriteResult, WriterHandle};

// The fixture builder (`fixture/catalog.rs`) names this crate as the binary sees it.
#[cfg(test)]
extern crate self as lodestash_engine;

#[cfg(test)]
pub(crate) mod testkit;
#[cfg(test)]
mod tests_appraise;
#[cfg(test)]
mod tests_auto_identify;
#[cfg(test)]
mod tests_engine;
#[cfg(test)]
mod tests_facets;
#[cfg(test)]
mod tests_failures;
#[cfg(test)]
mod tests_identity;
#[cfg(test)]
mod tests_integrity;
#[cfg(test)]
mod tests_pause;
#[cfg(test)]
mod tests_read_sql;
#[cfg(test)]
mod tests_requeue;
#[cfg(test)]
mod tests_watch;
