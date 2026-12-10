use std::collections::HashSet;

use globset::{GlobBuilder, GlobMatcher};
use satra_types::TitleKey;
use serde::{Deserialize, Serialize};

use crate::{
    engine::LibraryError,
    model::{EpisodeSpan, MatchRuleId, RelativePath},
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct MatchRule {
    pub id: MatchRuleId,
    pub target: RuleTarget,
    pub pattern: String,
    pub action: RuleAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum RuleTarget {
    Path,
    Name,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum RuleAction {
    Ignore,
    Match {
        title: TitleKey,
        episodes: EpisodeFormula,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum EpisodeFormula {
    Parsed,
    Offset(i32),
    Fixed(EpisodeSpan),
}

pub(crate) struct Rules(Vec<(MatchRule, GlobMatcher)>);

impl Rules {
    pub(crate) fn compile(rules: Vec<MatchRule>) -> Result<Self, LibraryError> {
        let mut compiled = Vec::new();
        let mut ids = HashSet::new();

        for rule in rules {
            if !ids.insert(rule.id) {
                return Err(LibraryError::DuplicateRule(rule.id));
            }

            let matcher = GlobBuilder::new(&rule.pattern)
                .literal_separator(true)
                .case_insensitive(true)
                .build()
                .map_err(|source| LibraryError::Glob {
                    rule: rule.id,
                    source: Box::new(source),
                })?
                .compile_matcher();

            compiled.push((rule, matcher));
        }

        Ok(Self(compiled))
    }

    pub(crate) fn first(&self, path: &RelativePath) -> Option<&MatchRule> {
        self.0.iter().find_map(|(rule, matcher)| {
            let path = path.as_path();
            let matched = match rule.target {
                RuleTarget::Path => matcher.is_match(path),
                RuleTarget::Name => path.file_name().is_some_and(|name| matcher.is_match(name)),
            };

            matched.then_some(rule)
        })
    }
}
