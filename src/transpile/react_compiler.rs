use std::path::Path;

use oxc::allocator::Allocator;
use oxc::ast::ast::Program;
use oxc::diagnostics::{Diagnostic, Diagnostics, NamedSource, OxcDiagnostic, Severity};
use oxc::semantic::SemanticBuilder;
use oxc_react_compiler::{CompileResult, CompilerTarget, PluginOptions, compile as compile_react};

use crate::core::{Error, Result, util};

const REACT_TARGET: &str = "18";

pub struct ReactCompiler {
    options: PluginOptions,
}

impl Default for ReactCompiler {
    fn default() -> Self {
        Self::new()
    }
}

impl ReactCompiler {
    pub fn new() -> Self {
        Self {
            options: PluginOptions {
                target: CompilerTarget::Version(REACT_TARGET.to_string()),
                ..PluginOptions::default()
            },
        }
    }

    pub fn compile<'a>(
        &self,
        program: &mut Program<'a>,
        allocator: &'a Allocator,
        path: &Path,
        source: &str,
    ) -> Result<()> {
        let result = {
            let semantic_ret = SemanticBuilder::new()
                .with_check_syntax_error(true)
                .with_build_nodes(true)
                .build(program);
            if !semantic_ret.diagnostics.is_empty() {
                return Err(Error::parse(
                    path,
                    format!(
                        "oxc semantic errors: {}",
                        render_diagnostics(&semantic_ret.diagnostics, path, source)
                    ),
                ));
            }
            compile_react(
                program,
                &semantic_ret.semantic,
                allocator,
                self.options.clone(),
            )
        };

        let (output, diagnostics) = match result {
            CompileResult::Success {
                output,
                diagnostics,
            } => (output, diagnostics),
            CompileResult::Fatal { diagnostics } => {
                return Err(Error::transpile(
                    path,
                    format!(
                        "React Compiler failed:\n{}",
                        render_diagnostics(&diagnostics, path, source)
                    ),
                ));
            }
        };

        for diagnostic in &diagnostics {
            if diagnostic.severity == Severity::Error {
                tracing::warn!(
                    path = %path.display(),
                    "React Compiler skipped a component or hook: {}",
                    summarize_diagnostic(diagnostic, source)
                );
            }
            tracing::debug!(
                path = %path.display(),
                "React Compiler diagnostic:\n{}",
                render_diagnostic(diagnostic, path, source)
            );
        }

        if let Some(output) = output {
            output.transform(program);
        }

        Ok(())
    }
}

fn render_diagnostics(diagnostics: &Diagnostics, path: &Path, source: &str) -> String {
    diagnostics
        .iter()
        .map(|diagnostic| render_diagnostic(diagnostic, path, source))
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_diagnostic(diagnostic: &OxcDiagnostic, path: &Path, source: &str) -> String {
    diagnostic
        .clone()
        .render_with_source_code(NamedSource::new(path.display().to_string(), source))
}

fn summarize_diagnostic(diagnostic: &OxcDiagnostic, source: &str) -> String {
    let mut summary = diagnostic.to_string();
    if let Some(offset) = diagnostic
        .labels()
        .first()
        .map(|label| label.offset() as usize)
    {
        let (line, column) = util::line_column(source, offset);
        summary.push_str(&format!(" ({line}:{column})"));
    }
    summary
}
