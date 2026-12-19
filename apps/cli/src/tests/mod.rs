#[cfg(feature = "migrations")]
use super::database::plan_migration_rollback;
use super::{
    cli::Cli,
    commands::doctor_report,
    database::{create_migration_files, database_connection_error, database_inspection},
    output::terminal_safe,
    service::{add_workspace_member, remove_service, scaffold_service, set_service_enabled},
};
use axvora_core::{ServiceDescriptor, ServiceId};
use axvora_db::{DatabaseConfig, DatabaseId};
use clap::Parser;
use std::fs;

struct BrokenPipeWriter;

impl std::io::Write for BrokenPipeWriter {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct BrokenPipeOnFlushWriter;

impl std::io::Write for BrokenPipeOnFlushWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe))
    }
}

mod cli;
mod db_doctor;
mod service;
