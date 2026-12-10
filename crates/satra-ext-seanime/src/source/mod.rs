mod arrow_this;
mod using_identifier;

use std::path::Path;

use oxc::{
    allocator::Allocator,
    ast::{
        ast::{Program, Statement},
        builder::AstBuilder,
    },
    codegen::Codegen,
    parser::Parser,
    semantic::SemanticBuilder,
    span::SourceType,
    transformer::{TransformOptions, Transformer},
};

use self::{arrow_this::anchor_this_in_nested_arrows, using_identifier::rename_using_identifiers};
use crate::manifest::{Language, SeanimeManifest};

#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    #[error("Go extensions cannot run outside Seanime")]
    GoExtension,
    #[error("extension language is unknown")]
    UnknownLanguage,
    #[error("source does not parse: {messages:?}")]
    Parse { messages: Vec<String> },
    #[error("TypeScript transform failed: {messages:?}")]
    Transform { messages: Vec<String> },
    #[error("the transpiler crashed on this source")]
    TranspilerCrashed,
}

pub fn substitute_placeholders<'a>(
    source: &str,
    values: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> String {
    values
        .into_iter()
        .fold(source.to_owned(), |text, (name, value)| {
            text.replace(&format!("{{{{{name}}}}}"), value)
        })
}

pub(crate) fn source_type_for(language: Language) -> Result<SourceType, SourceError> {
    match language {
        Language::JavaScript => Ok(SourceType::script()),
        Language::TypeScript => Ok(SourceType::script().with_typescript(true)),
        Language::Go => Err(SourceError::GoExtension),
        Language::Unknown => Err(SourceError::UnknownLanguage),
    }
}

pub fn transpile(source: &str, language: Language) -> Result<String, SourceError> {
    std::panic::catch_unwind(|| transpile_unguarded(source, language))
        .unwrap_or(Err(SourceError::TranspilerCrashed))
}

fn transpile_unguarded(source: &str, language: Language) -> Result<String, SourceError> {
    let source_type = source_type_for(language)?;

    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, source_type).parse();

    if !parsed.diagnostics.is_empty() {
        return Err(SourceError::Parse {
            messages: parsed.diagnostics.iter().map(ToString::to_string).collect(),
        });
    }

    let mut program = parsed.program;

    if source_type.is_typescript() {
        strip_typescript(&allocator, &mut program)?;
    }

    let rewrites = anchor_this_in_nested_arrows(AstBuilder::new(&allocator), &mut program)
        + rename_using_identifiers(&allocator, source, &mut program);

    if rewrites == 0 && !source_type.is_typescript() {
        return Ok(source.to_owned());
    }

    Ok(Codegen::new().build(&program).code)
}

fn strip_typescript<'a>(
    allocator: &'a Allocator,
    program: &mut Program<'a>,
) -> Result<(), SourceError> {
    let scoping = SemanticBuilder::new()
        .with_enum_eval(true)
        .build(program)
        .semantic
        .into_scoping();

    let transformed = Transformer::new(
        allocator,
        Path::new("extension.ts"),
        &TransformOptions::default(),
    )
    .build_with_scoping(scoping, program);

    if transformed.diagnostics.is_empty() {
        program.body.retain(|statement| !is_empty_export(statement));
        return Ok(());
    }

    Err(SourceError::Transform {
        messages: transformed
            .diagnostics
            .iter()
            .map(ToString::to_string)
            .collect(),
    })
}

fn is_empty_export(statement: &Statement<'_>) -> bool {
    matches!(
        statement,
        Statement::ExportNamedDeclaration(export) if export.specifiers.is_empty()
    )
}

pub fn prepare_source(
    manifest: &SeanimeManifest,
    payload: &str,
    preferences: &[(String, String)],
) -> Result<String, SourceError> {
    let configured_names: Vec<(String, String)> = manifest
        .user_config
        .iter()
        .flat_map(|config| config.fields.iter())
        .map(|field| {
            let value = preferences
                .iter()
                .find(|(name, _)| name == &field.name)
                .map_or_else(|| field.default.clone(), |(_, value)| value.clone());
            (field.name.clone(), value)
        })
        .collect();

    let substituted = substitute_placeholders(
        payload,
        configured_names
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
    );
    transpile(&substituted, manifest.language)
}

#[cfg(test)]
mod tests {
    use super::{substitute_placeholders, transpile};
    use crate::manifest::Language;

    #[test]
    fn strips_types_without_lowering_modern_syntax() {
        let source = r#"
            enum Quality { High = "1080p", Low = "480p" }
            interface Item { id: string }
            class Provider {
                private base: string = "https://example.org";
                #secret = 1;
                async search(query: string): Promise<Item[]> {
                    const item = { id: query } as Item;
                    return [item].filter((entry) => entry?.id ?? false);
                }
            }
        "#;

        let output = transpile(source, Language::TypeScript).expect("transpiles");

        assert!(output.contains("class Provider"));
        assert!(output.contains("async search(query)"));
        assert!(output.contains("#secret"));
        assert!(output.contains("?."));
        assert!(!output.contains("interface"));
        assert!(!output.contains(": string"));
        assert!(!output.contains("import "));
    }

    #[test]
    fn arrow_functions_capture_this_lexically() {
        let source = r#"
            class Provider {
                f() { return true; }
                run() { return [1].filter(() => [1].some(() => this.f())); }
            }
        "#;

        let output = transpile(source, Language::JavaScript).expect("transpiles");

        assert!(output.contains("filter(() => (this, [1].some(() => this.f())))"));
    }

    #[test]
    fn javascript_without_nested_this_is_left_untouched() {
        let source = "class Provider { run() { return [1].map((x) => [x].map((y) => y + 1)); } }";

        assert_eq!(
            transpile(source, Language::JavaScript).expect("transpiles"),
            source
        );
    }

    #[test]
    fn block_bodied_arrows_and_deep_nesting_are_anchored() {
        let source = r#"
            class Provider {
                f() { return 1; }
                run() {
                    return [1].map(() => {
                        const g = () => [2].map(() => this.f());
                        return g();
                    });
                }
                other() { return function () { return [1].map(() => () => this); }; }
            }
        "#;

        let output = transpile(source, Language::JavaScript).expect("transpiles");
        let compact = output.split_whitespace().collect::<Vec<_>>().join(" ");

        assert!(
            compact.contains("map(() => { this; const g = () => (this, [2].map(() => this.f()));")
        );
        assert!(compact.contains("map(() => (this, () => this))"));
    }

    #[test]
    fn using_identifiers_are_renamed_but_keys_survive() {
        let source = "const using = 1; const { using: a } = { using }; const r = [using, a, { using }.using];";

        let output = transpile(source, Language::JavaScript).expect("transpiles");
        let compact = output.split_whitespace().collect::<Vec<_>>().join(" ");

        assert!(compact.contains("const using$ = 1;"));
        assert!(compact.contains("{ using: a } = { using: using$ }"));
        assert!(compact.contains("[ using$, a, { using: using$ }.using ];"));
    }

    #[test]
    fn typescript_type_exports_leave_no_module_syntax() {
        let source = "class Provider {} export interface Item { id: string }";

        let output = transpile(source, Language::TypeScript).expect("transpiles");

        assert!(!output.contains("export"));
    }

    #[test]
    fn placeholders_are_replaced_everywhere() {
        let substituted = substitute_placeholders(
            "const a = '{{mirror}}'; const b = {{limit}};",
            [("mirror", "https://m.example"), ("limit", "20")],
        );

        assert_eq!(substituted, "const a = 'https://m.example'; const b = 20;");
    }

    #[test]
    fn go_extensions_are_rejected() {
        assert!(transpile("package main", Language::Go).is_err());
    }
}
