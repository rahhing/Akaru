use std::collections::BTreeMap;

use serde::Serialize;

use crate::evaluate::Evaluation;

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Census {
    pub generated_at: String,
    pub extensions: usize,
    pub providers_analyzed: usize,
    pub by_kind: BTreeMap<String, usize>,
    pub by_level: BTreeMap<String, usize>,
    pub by_decision: BTreeMap<String, usize>,
    pub findings: BTreeMap<String, usize>,
    pub globals: BTreeMap<String, usize>,
    pub api_paths: BTreeMap<String, usize>,
}

pub fn build(evaluations: &[Evaluation], generated_at: &str) -> Census {
    let mut census = Census {
        generated_at: generated_at.to_owned(),
        extensions: evaluations.len(),
        ..Census::default()
    };

    for evaluation in evaluations {
        *census
            .by_kind
            .entry(evaluation.entry.manifest.kind.as_str().to_owned())
            .or_default() += 1;
        *census
            .by_decision
            .entry(evaluation.decision.code().to_owned())
            .or_default() += 1;

        if let Some(level) = evaluation.level {
            census.providers_analyzed += 1;
            *census
                .by_level
                .entry(level.as_str().to_owned())
                .or_default() += 1;
        }
        for finding in &evaluation.findings {
            *census
                .findings
                .entry(finding.code().to_owned())
                .or_default() += 1;
        }
        if let Some(analysis) = &evaluation.analysis {
            for global in &analysis.globals {
                *census.globals.entry(global.clone()).or_default() += 1;
            }
            for path in &analysis.api_paths {
                *census.api_paths.entry(path.clone()).or_default() += 1;
            }
        }
    }
    census
}
