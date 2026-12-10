use std::{io, path::Path};

use satra_types::ServerBackend;
use serde::Serialize;
use tempfile::NamedTempFile;
use url::Url;

use crate::{
    ProfileSettings,
    diagnostics::{
        Diagnostics, LogEntry,
        redact::{Redaction, address_hosts, sanitize_url},
    },
    settings::{HomeLibrarySource, InterfaceSettings},
};

#[derive(Clone, Copy, Debug, Default)]
pub struct ExportOptions {
    pub include_server_addresses: bool,
}

#[derive(Clone, Debug)]
pub struct DiagnosticServer {
    pub kind: ServerBackend,
    pub addresses: Vec<Url>,
}

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("could not open a temporary diagnostics export file")]
    Create(#[source] io::Error),
    #[error("could not write the diagnostics export")]
    Write(#[source] serde_json::Error),
    #[error("could not sync the diagnostics export")]
    Sync(#[source] io::Error),
    #[error("could not save the diagnostics export at the chosen path")]
    Save(#[source] io::Error),
}

pub fn export(
    destination: &Path,
    diagnostics: &Diagnostics,
    settings: &ProfileSettings,
    servers: &[DiagnosticServer],
    options: ExportOptions,
) -> Result<(), ExportError> {
    let addresses = servers
        .iter()
        .flat_map(|server| server.addresses.iter().cloned())
        .collect::<Vec<_>>();
    let hosts = address_hosts(&addresses);
    let redaction = Redaction {
        file_paths: true,
        hide_addresses: !options.include_server_addresses,
        hosts: hosts.as_ref(),
    };
    let mut logs = diagnostics.recent_logs();
    let mut interface = settings.interface.clone();
    let platform = os_info::get();

    for entry in &mut logs {
        scrub_entry(entry, &redaction);
    }

    interface.banners.background_image = None;
    interface.banners.banner_image = None;

    let bundle = Bundle {
        format_version: 1,
        app: AppVersion {
            name: "Satra",
            version: env!("CARGO_PKG_VERSION"),
        },
        platform: Platform {
            name: platform.os_type().to_string(),
            version: platform.version().to_string(),
            architecture: std::env::consts::ARCH,
        },
        settings: ExportedSettings {
            interface,
            library_source: settings.home.library_source,
        },
        servers: servers
            .iter()
            .map(|server| {
                let addresses = options.include_server_addresses.then(|| {
                    server
                        .addresses
                        .iter()
                        .filter(|url| matches!(url.scheme(), "http" | "https"))
                        .cloned()
                        .filter_map(sanitize_url)
                        .map(|mut url| {
                            url.set_query(None);

                            url.into()
                        })
                        .collect()
                });

                ExportedServer {
                    kind: server.kind,
                    addresses,
                }
            })
            .collect(),
        logs,
    };

    let directory = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut file = NamedTempFile::new_in(directory).map_err(ExportError::Create)?;

    serde_json::to_writer_pretty(file.as_file_mut(), &bundle).map_err(ExportError::Write)?;
    file.as_file().sync_all().map_err(ExportError::Sync)?;
    file.persist_noclobber(destination)
        .map_err(|error| ExportError::Save(error.error))?;

    Ok(())
}

fn scrub_entry(entry: &mut LogEntry, redaction: &Redaction<'_>) {
    entry.target = redaction.text(&entry.target);
    entry.fields = std::mem::take(&mut entry.fields)
        .into_iter()
        .map(|(key, value)| (redaction.text(&key), redaction.field(&key, &value)))
        .collect();

    for span in &mut entry.spans {
        span.name = redaction.text(&span.name);
        span.fields = std::mem::take(&mut span.fields)
            .into_iter()
            .map(|(key, value)| (redaction.text(&key), redaction.field(&key, &value)))
            .collect();
    }
}

#[derive(Serialize)]
struct Bundle {
    format_version: u16,
    app: AppVersion,
    platform: Platform,
    settings: ExportedSettings,
    servers: Vec<ExportedServer>,
    logs: Vec<LogEntry>,
}

#[derive(Serialize)]
struct AppVersion {
    name: &'static str,
    version: &'static str,
}

#[derive(Serialize)]
struct Platform {
    name: String,
    version: String,
    architecture: &'static str,
}

#[derive(Serialize)]
struct ExportedSettings {
    interface: InterfaceSettings,
    library_source: HomeLibrarySource,
}

#[derive(Serialize)]
struct ExportedServer {
    kind: ServerBackend,
    #[serde(skip_serializing_if = "Option::is_none")]
    addresses: Option<Vec<String>>,
}
