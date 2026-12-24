use super::link::web_link;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Anime,
    Manga,
    Library,
    Search,
    Advanced,
    Go,
    Link,
    Magnet,
    Logs,
    Reload,
    Spoilers,
}

pub struct Definition {
    pub name: &'static str,
    pub label: &'static str,
    pub command: Command,
}

pub const COMMANDS: &[Definition] = &[
    Definition {
        name: "anime",
        label: "Search for anime",
        command: Command::Anime,
    },
    Definition {
        name: "manga",
        label: "Search for manga",
        command: Command::Manga,
    },
    Definition {
        name: "library",
        label: "Search my library",
        command: Command::Library,
    },
    Definition {
        name: "search",
        label: "Search everywhere",
        command: Command::Search,
    },
    Definition {
        name: "advanced",
        label: "Search with every filter",
        command: Command::Advanced,
    },
    Definition {
        name: "go",
        label: "Open a page or a setting",
        command: Command::Go,
    },
    Definition {
        name: "link",
        label: "Play or download from a web link",
        command: Command::Link,
    },
    Definition {
        name: "magnet",
        label: "Send a magnet link",
        command: Command::Magnet,
    },
    Definition {
        name: "logs",
        label: "Show recent logs",
        command: Command::Logs,
    },
    Definition {
        name: "reload",
        label: "Reload this page",
        command: Command::Reload,
    },
    Definition {
        name: "spoilers",
        label: "Turn spoiler protection on or off",
        command: Command::Spoilers,
    },
];

#[derive(Debug, PartialEq, Eq)]
pub enum Input<'a> {
    Empty,
    Query(&'a str),
    Commands(&'a str),
    Command(Command, &'a str),
    UnexpectedArgument(Command),
    UnknownCommand,
}

pub fn parse(input: &str) -> Input<'_> {
    let input = input.trim_start();
    let Some(command) = input.strip_prefix('/') else {
        return if input.is_empty() {
            Input::Empty
        } else if input
            .get(..8)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("magnet:?"))
        {
            Input::Command(Command::Magnet, input.trim())
        } else if web_link(input.trim()).is_some() {
            Input::Command(Command::Link, input.trim())
        } else {
            Input::Query(input.trim())
        };
    };
    let (name, value) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    let value = value.trim();

    if let Some(definition) = COMMANDS
        .iter()
        .find(|definition| definition.name.eq_ignore_ascii_case(name))
    {
        return if !value.is_empty() && !definition.command.takes_text() {
            Input::UnexpectedArgument(definition.command)
        } else {
            Input::Command(definition.command, value)
        };
    }

    if value.is_empty()
        && COMMANDS
            .iter()
            .any(|definition| definition.name.starts_with(&name.to_ascii_lowercase()))
    {
        Input::Commands(name)
    } else {
        Input::UnknownCommand
    }
}

impl Input<'_> {
    pub fn searches(&self) -> bool {
        matches!(
            self,
            Self::Query(_)
                | Self::Command(
                    Command::Anime | Command::Manga | Command::Library | Command::Search,
                    _
                )
        )
    }
}

impl Command {
    pub fn takes_text(self) -> bool {
        !matches!(
            self,
            Self::Advanced | Self::Logs | Self::Reload | Self::Spoilers
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, Input, parse};

    #[test]
    fn parses_queries_and_case_insensitive_scoped_commands() {
        assert_eq!(parse("  "), Input::Empty);
        assert_eq!(parse("  Space Brothers  "), Input::Query("Space Brothers"));
        assert_eq!(parse("/"), Input::Commands(""));
        assert_eq!(parse("/Ma"), Input::Commands("Ma"));
        assert_eq!(
            parse(" /ANIME   Space Brothers "),
            Input::Command(Command::Anime, "Space Brothers")
        );
        assert_eq!(
            parse("/manga\tBlue Period"),
            Input::Command(Command::Manga, "Blue Period")
        );
        assert_eq!(
            parse("/library library"),
            Input::Command(Command::Library, "library")
        );
        assert_eq!(parse("/search "), Input::Command(Command::Search, ""));
        assert_eq!(parse("/go sett"), Input::Command(Command::Go, "sett"));
    }

    #[test]
    fn only_titles_are_searched_for() {
        assert!(parse("dune").searches());
        assert!(parse("/manga dune").searches());
        assert!(!parse("").searches());
        assert!(!parse("/go dune").searches());
        assert!(!parse("/logs").searches());
    }

    #[test]
    fn recognizes_actions_and_rejects_stray_arguments() {
        assert_eq!(parse("/advanced"), Input::Command(Command::Advanced, ""));
        assert_eq!(parse("/logs"), Input::Command(Command::Logs, ""));
        assert_eq!(parse("/reload"), Input::Command(Command::Reload, ""));
        assert_eq!(
            parse("/spoilers off"),
            Input::UnexpectedArgument(Command::Spoilers)
        );
        assert_eq!(parse("/unknown"), Input::UnknownCommand);
        assert_eq!(parse("/se titles"), Input::UnknownCommand);
        assert_eq!(
            parse("/magnet magnet:?xt=urn:btih:example"),
            Input::Command(Command::Magnet, "magnet:?xt=urn:btih:example")
        );
        assert_eq!(
            parse("magnet:?xt=urn:btih:example"),
            Input::Command(Command::Magnet, "magnet:?xt=urn:btih:example")
        );
        assert_eq!(
            parse(" https://example.org/watch?v=1 "),
            Input::Command(Command::Link, "https://example.org/watch?v=1")
        );
        assert_eq!(
            parse("/link example.org/watch"),
            Input::Command(Command::Link, "example.org/watch")
        );
    }
}
