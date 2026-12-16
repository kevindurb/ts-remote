//! `ts-remote` host agent.

use std::path::PathBuf;
use std::process::ExitCode;

use ts_remote::config::{Config, ServeMode};
use ts_remote::server;
use ts_remote::tailscale::LocalApi;

const NAME: &str = env!("CARGO_PKG_NAME");
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{NAME}: {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[tokio::main]
async fn run() -> anyhow::Result<()> {
    let Some(options) = Options::parse(std::env::args().skip(1))? else {
        return Ok(());
    };

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| format!("{}=info,str0m=warn", env!("CARGO_CRATE_NAME")).into()),
        )
        .init();

    let mut config = Config::discover(options.config.as_deref())
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    if let Some(port) = options.port {
        config.port = port;
    }
    if options.no_serve {
        config.serve = ServeMode::Off;
    }

    let api = match options.localapi {
        Some(socket) => LocalApi::with_socket(socket),
        None => LocalApi::new(),
    };

    server::run(config, api, VERSION.to_string()).await
}

struct Options {
    config: Option<PathBuf>,
    port: Option<u16>,
    no_serve: bool,
    localapi: Option<PathBuf>,
}

impl Options {
    /// Parse arguments. `Ok(None)` means help or version was printed.
    fn parse(mut args: impl Iterator<Item = String>) -> anyhow::Result<Option<Self>> {
        let mut options = Self {
            config: None,
            port: None,
            no_serve: false,
            localapi: None,
        };
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "-h" | "--help" => {
                    help();
                    return Ok(None);
                }
                "-V" | "--version" => {
                    println!("{NAME} {VERSION}");
                    return Ok(None);
                }
                "--config" => {
                    let path = args
                        .next()
                        .ok_or_else(|| anyhow::anyhow!("--config needs a path"))?;
                    options.config = Some(PathBuf::from(path));
                }
                "--port" => {
                    let value = args
                        .next()
                        .ok_or_else(|| anyhow::anyhow!("--port needs a number"))?;
                    options.port = Some(value.parse()?);
                }
                "--no-serve" => options.no_serve = true,
                "--localapi" => {
                    let path = args
                        .next()
                        .ok_or_else(|| anyhow::anyhow!("--localapi needs a socket path"))?;
                    options.localapi = Some(PathBuf::from(path));
                }
                other => anyhow::bail!("unrecognized argument {other:?} (try --help)"),
            }
        }
        Ok(Some(options))
    }
}

fn help() {
    println!("{NAME} {VERSION} - tailnet-native remote desktop");
    println!();
    println!("Usage: {NAME} [OPTIONS]");
    println!();
    println!("Options:");
    println!("  --config PATH   Read this configuration file");
    println!("  --port PORT     Listen on this loopback port (0 picks one)");
    println!("  --no-serve      Do not register a Tailscale serve config");
    println!("  --localapi PATH Use this tailscaled LocalAPI socket");
    println!("  -h, --help      Show this help");
    println!("  -V, --version   Show the version");
}
