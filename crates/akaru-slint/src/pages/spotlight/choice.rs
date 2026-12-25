use akaru_app::{TitleKey, seerr::MediaKind};

use crate::{SpotlightCover, navigation::Page};

#[derive(Clone)]
pub enum Act {
    Open(Page),
    Play {
        title: TitleKey,
        copy: Option<TitleKey>,
        name: String,
    },
    Request(MediaKind, u32),
    Complete(String),
    Repeat(String),
    Everywhere,
    Advanced,
    Logs,
    Reload,
    Spoilers,
    SendMagnet,
    PlayLink(Option<usize>),
    SaveLink(Option<usize>),
    NextQuality,
    Browse(String),
    Retry,
    Nothing,
}

impl Act {
    pub fn verb(&self) -> &'static str {
        match self {
            Self::Open(_) | Self::Advanced => "Open",
            Self::Play { .. } | Self::PlayLink(_) => "Play",
            Self::SaveLink(_) => "Download",
            Self::NextQuality => "Quality",
            Self::Browse(_) => "Open in browser",
            Self::Retry => "Try again",
            Self::Request(..) => "Request",
            Self::Complete(_) => "Choose",
            Self::Repeat(_) => "Search again",
            Self::Everywhere => "Search",
            Self::Logs => "Show",
            Self::Reload => "Reload",
            Self::Spoilers => "Switch",
            Self::SendMagnet => "Send",
            Self::Nothing => "",
        }
    }
}

#[derive(Clone)]
pub struct Choice {
    pub title: String,
    pub detail: String,
    pub kind: &'static str,
    pub act: Act,
}

impl Choice {
    pub fn new(title: impl Into<String>, kind: &'static str, act: Act) -> Self {
        Self {
            title: title.into(),
            detail: String::new(),
            kind,
            act,
        }
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Rows,
    Pairs,
    Words,
}

pub struct Group {
    pub heading: &'static str,
    pub shape: Shape,
    pub choices: Vec<Choice>,
}

impl Group {
    pub fn new(heading: &'static str, shape: Shape, choices: Vec<Choice>) -> Self {
        Self {
            heading,
            shape,
            choices,
        }
    }
}

pub struct Tool {
    pub label: String,
    pub key: &'static str,
    pub aside: bool,
    pub act: Act,
}

impl Tool {
    pub fn near(label: impl Into<String>, key: &'static str, act: Act) -> Self {
        Self {
            label: label.into(),
            key,
            aside: false,
            act,
        }
    }

    pub fn aside(label: impl Into<String>, key: &'static str, act: Act) -> Self {
        Self {
            aside: true,
            ..Self::near(label, key, act)
        }
    }
}

pub struct Cover {
    pub view: SpotlightCover,
    pub label: String,
    pub open: Act,
    pub details: Option<Act>,
}
