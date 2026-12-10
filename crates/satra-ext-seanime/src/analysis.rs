use std::collections::BTreeSet;

use oxc::{
    allocator::Allocator,
    ast::ast::{
        CallExpression, Class, ClassElement, Expression, NewExpression, Program, Statement,
        StaticMemberExpression,
    },
    ast_visit::{Visit, walk},
    parser::Parser,
    semantic::SemanticBuilder,
};
use regex::Regex;
use serde::Serialize;

use crate::{
    manifest::Language,
    source::{SourceError, source_type_for},
};

const TRACKED_NAMESPACES: &[&str] = &[
    "$anilist",
    "$app",
    "$bufio",
    "$database",
    "$filepath",
    "$goFeed",
    "$habari",
    "$io",
    "$mime",
    "$os",
    "$scannerUtils",
    "$storage",
    "$store",
    "$torrentUtils",
    "$ui",
    "Buffer",
    "ChromeDP",
    "CryptoJS",
    "crypto",
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Analysis {
    pub globals: BTreeSet<String>,
    pub api_paths: BTreeSet<String>,
    pub provider_class: bool,
    pub provider_methods: BTreeSet<String>,
    pub placeholders: BTreeSet<String>,
    pub domains: BTreeSet<String>,
    pub uses_eval: bool,
    pub uses_function_constructor: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum AnalysisError {
    #[error(transparent)]
    Source(#[from] SourceError),
    #[error("source does not parse: {messages:?}")]
    Parse { messages: Vec<String> },
    #[error("the analyzer crashed on this source")]
    AnalyzerCrashed,
}

pub fn analyze(source: &str, language: Language) -> Result<Analysis, AnalysisError> {
    std::panic::catch_unwind(|| analyze_unguarded(source, language))
        .unwrap_or(Err(AnalysisError::AnalyzerCrashed))
}

fn analyze_unguarded(source: &str, language: Language) -> Result<Analysis, AnalysisError> {
    let source_type = source_type_for(language)?;
    let neutralized = neutralize_placeholders(source);

    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, &neutralized, source_type).parse();

    if !parsed.diagnostics.is_empty() {
        return Err(AnalysisError::Parse {
            messages: parsed.diagnostics.iter().map(ToString::to_string).collect(),
        });
    }

    let program = parsed.program;
    let semantic = SemanticBuilder::new().build(&program).semantic;
    let scoping = semantic.scoping();

    let mut analysis = Analysis::default();

    for (name, references) in scoping.root_unresolved_references() {
        let used_as_value = references
            .iter()
            .any(|reference| scoping.get_reference(*reference).is_value());
        if used_as_value {
            analysis.globals.insert(name.to_string());
        }
    }

    let mut collector = Collector {
        analysis: &mut analysis,
    };

    collector.visit_program(&program);
    collect_provider_class(&program, &mut analysis);

    analysis.placeholders = placeholders(source);
    analysis.domains = literal_domains(source);
    Ok(analysis)
}

fn neutralize_placeholders(source: &str) -> String {
    let pattern = Regex::new(r"\{\{\s*([A-Za-z0-9_\-]+)\s*\}\}").expect("valid pattern");
    pattern.replace_all(source, "0").into_owned()
}

fn placeholders(source: &str) -> BTreeSet<String> {
    let pattern = Regex::new(r"\{\{\s*([A-Za-z0-9_\-]+)\s*\}\}").expect("valid pattern");
    pattern
        .captures_iter(source)
        .filter_map(|captures| captures.get(1))
        .map(|name| name.as_str().to_owned())
        .collect()
}

fn literal_domains(source: &str) -> BTreeSet<String> {
    let pattern = Regex::new(r#"https?://([A-Za-z0-9][A-Za-z0-9\-.]*\.[A-Za-z]{2,})"#)
        .expect("valid pattern");
    pattern
        .captures_iter(source)
        .filter_map(|captures| captures.get(1))
        .map(|host| host.as_str().to_ascii_lowercase())
        .collect()
}

const PROVIDER_NAME: &str = "Provider";

fn collect_provider_class(program: &Program<'_>, analysis: &mut Analysis) {
    for statement in &program.body {
        match statement {
            Statement::ClassDeclaration(class)
                if class
                    .id
                    .as_ref()
                    .is_some_and(|id| id.name.as_str() == PROVIDER_NAME) =>
            {
                record_class(class, analysis);
            }
            Statement::FunctionDeclaration(function)
                if function
                    .id
                    .as_ref()
                    .is_some_and(|id| id.name.as_str() == PROVIDER_NAME) =>
            {
                analysis.provider_class = true;
            }
            Statement::VariableDeclaration(declaration) => {
                for declarator in &declaration.declarations {
                    let named_provider = declarator
                        .id
                        .get_binding_identifier()
                        .is_some_and(|id| id.name.as_str() == PROVIDER_NAME);
                    match &declarator.init {
                        Some(Expression::ClassExpression(class)) if named_provider => {
                            record_class(class, analysis);
                        }
                        Some(
                            Expression::FunctionExpression(_)
                            | Expression::ArrowFunctionExpression(_),
                        ) if named_provider => {
                            analysis.provider_class = true;
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

fn record_class(class: &Class<'_>, analysis: &mut Analysis) {
    analysis.provider_class = true;
    for element in &class.body.body {
        if let ClassElement::MethodDefinition(method) = element
            && let Some(name) = method.key.static_name()
        {
            analysis.provider_methods.insert(name.display().to_string());
        }
        if let ClassElement::PropertyDefinition(property) = element
            && property
                .value
                .as_ref()
                .is_some_and(|value| value.is_function())
            && let Some(name) = property.key.static_name()
        {
            analysis.provider_methods.insert(name.display().to_string());
        }
    }
}

struct Collector<'a> {
    analysis: &'a mut Analysis,
}

impl Collector<'_> {
    fn member_path(expression: &StaticMemberExpression<'_>) -> Option<String> {
        let mut segments = vec![expression.property.name.to_string()];
        let mut object = &expression.object;

        loop {
            match object {
                Expression::StaticMemberExpression(inner) => {
                    segments.push(inner.property.name.to_string());
                    object = &inner.object;
                }
                Expression::Identifier(identifier) => {
                    segments.push(identifier.name.to_string());
                    break;
                }
                _ => return None,
            }
        }
        segments.reverse();
        Some(segments.join("."))
    }
}

impl<'a> Visit<'a> for Collector<'_> {
    fn visit_static_member_expression(&mut self, expression: &StaticMemberExpression<'a>) {
        if let Some(path) = Self::member_path(expression) {
            let root = path.split('.').next().unwrap_or_default();
            if TRACKED_NAMESPACES.contains(&root) && self.analysis.globals.contains(root) {
                self.analysis.api_paths.insert(path);
            }
        }
        walk::walk_static_member_expression(self, expression);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Expression::Identifier(identifier) = &call.callee
            && identifier.name.as_str() == "eval"
        {
            self.analysis.uses_eval = true;
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, expression: &NewExpression<'a>) {
        if let Expression::Identifier(identifier) = &expression.callee
            && identifier.name.as_str() == "Function"
        {
            self.analysis.uses_function_constructor = true;
        }
        walk::walk_new_expression(self, expression);
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        walk::walk_class(self, class);
    }
}

#[cfg(test)]
mod tests {
    use super::analyze;
    use crate::manifest::Language;

    #[test]
    fn provider_class_expressions_are_recognised() {
        let analysis = analyze(
            "var Provider = class { search() {} getSettings() {} }",
            Language::JavaScript,
        )
        .unwrap();

        assert!(analysis.provider_class);
        assert!(analysis.provider_methods.contains("search"));
        assert!(analysis.provider_methods.contains("getSettings"));
    }

    #[test]
    fn finds_globals_paths_and_provider_methods() {
        let source = r#"
            /// <reference path="./core.d.ts" />
            class Provider {
                api = "{{mirror}}";
                getSettings(): Settings { return { episodeServers: [], supportsDub: false } }
                async search(opts: $app.AL_BaseAnime) {
                    const html = await (await fetch("https://anime.example.org/s?q=" + opts.query)).text();
                    const $ = LoadDoc(html);
                    const key = CryptoJS.enc.Utf8.parse("k");
                    return eval("1") && $scannerUtils.normalizeTitle(opts.query) && key;
                }
                findEpisodes = async (id: string) => [];
            }
        "#;

        let analysis = analyze(source, Language::TypeScript).expect("analyzes");

        assert!(analysis.provider_class);
        assert!(analysis.provider_methods.contains("search"));
        assert!(analysis.provider_methods.contains("findEpisodes"));
        assert!(analysis.globals.contains("fetch"));
        assert!(analysis.globals.contains("LoadDoc"));
        assert!(!analysis.globals.contains("$app"));
        assert!(analysis.api_paths.contains("CryptoJS.enc.Utf8.parse"));
        assert!(analysis.api_paths.contains("$scannerUtils.normalizeTitle"));
        assert!(analysis.placeholders.contains("mirror"));
        assert!(analysis.domains.contains("anime.example.org"));
        assert!(analysis.uses_eval);
    }
}
