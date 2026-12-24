mod client;
mod guard;
mod retry_after;
mod roots;
#[cfg(feature = "stand-in")]
mod stage;
#[cfg(not(feature = "stand-in"))]
#[path = "open_net.rs"]
mod stage;
mod tls;

pub use client::{
    ClientProfile, FetchError, FetchRequest, FetchResponse, FetchStreamResponse, PROBE_CONNECTIONS,
    RedirectMode, ScopedClient, akaru_user_agent, public_media_client, validate_public_url,
};
pub use guard::{AddressPolicy, is_public_address};
pub use retry_after::RetryAfter;
#[cfg(feature = "stand-in")]
pub use stage::{StageError, send_everything_to};
pub use stage::{address_of, is_closed_off, place_of};

pub mod happy_eyeballs;
pub mod server;
pub mod websocket;
