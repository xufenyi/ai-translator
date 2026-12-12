use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::translation::{Finish, TranslationError};

pub const LOG_FILE: &str = "diagnostics.log";

#[derive(Clone, Copy, Debug)]
pub enum Event {
    ApplicationStarted,
    PreferencesSaved,
    TranslationStarted,
    TranslationStopped,
    TranslationCompleted,
    TranslationIncomplete,
    MissingConfiguration,
    ConnectionFailed,
    Timeout,
    HttpFailure(u16),
    InvalidResponse,
}

impl Event {
    pub fn for_outcome(outcome: &Result<Finish, TranslationError>) -> Self {
        match outcome {
            Ok(Finish::Completed) => Self::TranslationCompleted,
            Ok(Finish::Incomplete(_)) => Self::TranslationIncomplete,
            Ok(Finish::Cancelled) => Self::TranslationStopped,
            Err(TranslationError::Http { status, .. }) => Self::HttpFailure(*status),
            Err(TranslationError::Timeout(_)) => Self::Timeout,
            Err(TranslationError::Network | TranslationError::Client) => Self::ConnectionFailed,
            Err(
                TranslationError::Service
                | TranslationError::MalformedResponse
                | TranslationError::ResponseLimit
                | TranslationError::EmptyResponse,
            ) => Self::InvalidResponse,
            Err(_) => Self::MissingConfiguration,
        }
    }
}

pub fn write(directory: &Path, event: Event) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(directory.join(LOG_FILE))?;
    let unix_time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    file.write_all(format!("{} {event:?}\n", unix_time.as_secs()).as_bytes())
}

pub fn clear(directory: &Path) -> io::Result<()> {
    match fs::remove_file(directory.join(LOG_FILE)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
