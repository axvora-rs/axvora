use std::process::ExitCode;

use clap::Parser;

mod add;
mod api;
mod api_test;
mod cli;
mod commands;
mod composition;
mod config;
mod database;
mod dev;
mod extract;
mod file_ops;
mod module_manifest;
mod output;
mod project;
mod resource;
mod service;
#[cfg(test)]
mod tests;

use cli::Cli;
use output::human_error;

#[tokio::main]
async fn main() -> ExitCode {
    match commands::execute(Cli::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            human_error(&error);
            ExitCode::FAILURE
        }
    }
}
