use std::{
    env, io,
    net::{AddrParseError, IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    process::ExitCode,
};

use akaru_stage::{Service, Setting, Stage, StageError};
#[cfg(unix)]
use tokio::signal::unix::{SignalKind, signal};
use tokio::{runtime::Runtime, signal::ctrl_c};

const USAGE: &str = "akaru-stage [--listen 127.0.0.1:4700] [--props FOLDER] [--voices FOLDER]";
const USUAL_PLACE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 4700);
const FILM_SECONDS: u64 = 120;

#[derive(Debug, thiserror::Error)]
enum Problem {
    #[error("{0} needs a value. {USAGE}")]
    MissingValue(&'static str),
    #[error("{0} is unknown. {USAGE}")]
    UnknownArgument(String),
    #[error("--listen needs an address such as 127.0.0.1:4700")]
    Address(#[from] AddrParseError),
    #[error("the made-up services can't use a folder")]
    Folder(#[from] io::Error),
    #[error(transparent)]
    Stage(#[from] StageError),
    #[cfg(feature = "link")]
    #[error(transparent)]
    ClosedOff(#[from] akaru_net::StageError),
    #[cfg(feature = "link")]
    #[error(transparent)]
    Computer(#[from] akaru_stage::PeerError),
}

struct Plan {
    listen: SocketAddr,
    props: Option<PathBuf>,
    voices: Option<PathBuf>,
}

impl Plan {
    fn parse(mut arguments: impl Iterator<Item = String>) -> Result<Self, Problem> {
        let mut plan = Self {
            listen: USUAL_PLACE,
            props: None,
            voices: None,
        };

        while let Some(argument) = arguments.next() {
            let mut value = |name| arguments.next().ok_or(Problem::MissingValue(name));

            match argument.as_str() {
                "--listen" => plan.listen = value("--listen")?.parse()?,
                "--props" => plan.props = Some(value("--props")?.into()),
                "--voices" => plan.voices = Some(value("--voices")?.into()),
                _ => return Err(Problem::UnknownArgument(argument)),
            }
        }

        Ok(plan)
    }
}

#[cfg(unix)]
async fn asked_to_end() -> io::Result<()> {
    let mut stopped = signal(SignalKind::terminate())?;

    tokio::select! {
        ended = ctrl_c() => ended,
        _ = stopped.recv() => Ok(()),
    }
}

#[cfg(not(unix))]
async fn asked_to_end() -> io::Result<()> {
    ctrl_c().await
}

async fn play(plan: Plan) -> Result<(), Problem> {
    let own = tempfile::tempdir()?;
    let props = plan.props.unwrap_or_else(|| own.path().join("props"));

    let mut stage = Stage::open(
        plan.listen,
        Setting {
            props: &props,
            voices: plan.voices,
            film_seconds: FILM_SECONDS,
        },
    )
    .await?;

    stage.share_a_torrent(own.path()).await?;

    #[cfg(feature = "link")]
    {
        akaru_net::send_everything_to(stage.base().clone())?;
        stage.bring_a_computer().await?;
    }

    stage.welcome(&Service::ALL);

    println!("The made-up services answer at {}", stage.base());

    tokio::select! {
        () = stage.until_closed() => Ok(()),
        ended = asked_to_end() => Ok(ended?),
    }
}

fn main() -> ExitCode {
    let ended =
        Plan::parse(env::args().skip(1)).and_then(|plan| Runtime::new()?.block_on(play(plan)));

    match ended {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}
