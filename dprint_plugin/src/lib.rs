use crate::config::{PluginOptions, resolve_config};
use dprint_core::{
    configuration::{ConfigKeyMap, GlobalConfiguration},
    plugins::{
        CheckConfigUpdatesMessage, ConfigChange, FormatError as DprintFormatError, FormatResult,
        PluginInfo, PluginResolveConfigurationResult, SyncFormatRequest, SyncHostFormatRequest,
        SyncPluginHandler, format_file_bytes_as_text, is_same_text,
    },
};
use markup_fmt::{
    Arena, FormatError, Hints, Language,
    config::{FormatOptions, Quotes, ScriptFormatter},
    format_text,
};
use std::path::Path;

mod config;

#[derive(Default)]
pub struct MarkupFmtPluginHandler {
    arena: Arena,
}

impl SyncPluginHandler<PluginOptions> for MarkupFmtPluginHandler {
    fn plugin_info(&mut self) -> PluginInfo {
        let version = env!("CARGO_PKG_VERSION").to_string();
        PluginInfo {
            name: env!("CARGO_PKG_NAME").to_string(),
            version: version.clone(),
            config_key: "markup".to_string(),
            help_url: "https://github.com/g-plane/markup_fmt".to_string(),
            config_schema_url: format!(
                "https://plugins.dprint.dev/g-plane/markup_fmt/v{version}/schema.json",
            ),
            update_url: Some("https://plugins.dprint.dev/g-plane/markup_fmt/latest.json".into()),
            supports_range_formatting: false,
            skip_stable_format: false,
        }
    }

    fn license_text(&mut self) -> String {
        include_str!("../../LICENSE").into()
    }

    fn resolve_config(
        &mut self,
        config: ConfigKeyMap,
        global_config: &GlobalConfiguration,
    ) -> PluginResolveConfigurationResult<PluginOptions> {
        resolve_config(config, global_config)
    }

    fn check_config_updates(
        &self,
        _: CheckConfigUpdatesMessage,
    ) -> Result<Vec<ConfigChange>, DprintFormatError> {
        Ok(Vec::new())
    }

    fn format(
        &mut self,
        request: SyncFormatRequest<PluginOptions>,
        mut format_with_host: impl FnMut(SyncHostFormatRequest) -> FormatResult,
    ) -> FormatResult {
        format_file_bytes_as_text(request.file_bytes, request.range, |source, _| {
            let format_result = format_text(
                &source,
                select_language(request.file_path, request.config),
                &request.config.format,
                &self.arena,
                |code, hints| {
                    let mut file_name = request
                        .file_path
                        .file_name()
                        .expect("missing file name")
                        .to_owned();
                    file_name.push("#.");
                    file_name.push(hints.ext);
                    let additional_config = build_additional_config(hints, &request.config.format);
                    format_with_host(SyncHostFormatRequest {
                        file_path: &request.file_path.with_file_name(file_name),
                        file_bytes: code.as_bytes(),
                        range: None,
                        override_config: &additional_config,
                    })
                    .and_then(|result| match result {
                        Some(code) => String::from_utf8(code)
                            .map(|s| s.into())
                            .map_err(DprintFormatError::from),
                        None => Ok(code.into()),
                    })
                    .map_err(|error| anyhow::anyhow!(error))
                },
            );
            self.arena.reset();
            match format_result {
                Ok(formatted) => Ok((!is_same_text(&*source, &formatted)).then_some(formatted)),
                Err(FormatError::Syntax(error)) => Err(DprintFormatError::new(error)),
                Err(FormatError::External(errors)) => {
                    let msg = errors.into_iter().fold(
                        String::from("failed to format code with external formatter:\n"),
                        |mut msg, error| {
                            msg.push_str(&format!("{error}\n"));
                            msg
                        },
                    );
                    Err(DprintFormatError::from(msg))
                }
            }
        })
    }
}

#[cfg(target_arch = "wasm32")]
dprint_core::generate_plugin_code!(
    MarkupFmtPluginHandler,
    MarkupFmtPluginHandler::default(),
    PluginOptions
);

#[doc(hidden)]
pub fn build_additional_config(hints: Hints, config: &FormatOptions) -> ConfigKeyMap {
    let mut additional_config = ConfigKeyMap::new();
    additional_config.insert("lineWidth".into(), (hints.print_width as i32).into());
    additional_config.insert("printWidth".into(), (hints.print_width as i32).into());
    additional_config.insert("fileIndentLevel".into(), (hints.indent_level as i32).into());

    if hints.attr {
        match config.language.quotes {
            Quotes::Double => {
                if matches!(
                    config.language.script_formatter,
                    Some(ScriptFormatter::Biome)
                ) {
                    additional_config.insert("javascriptQuoteStyle".into(), "single".into());
                } else {
                    additional_config.insert("quoteStyle".into(), "alwaysSingle".into());
                }
            }
            Quotes::Single => {
                if matches!(
                    config.language.script_formatter,
                    Some(ScriptFormatter::Biome)
                ) {
                    additional_config.insert("javascriptQuoteStyle".into(), "double".into());
                } else {
                    additional_config.insert("quoteStyle".into(), "alwaysDouble".into());
                }
            }
        }
        if hints.ext == "css" {
            additional_config.insert("singleLineTopLevelDeclarations".into(), true.into());
        }
    }

    additional_config
}

fn select_language(path: impl AsRef<Path>, config: &PluginOptions) -> Language {
    let path = path.as_ref();
    path.extension()
        .and_then(|ext| config.extensions.get(ext.to_str()?))
        .cloned()
        .or_else(|| markup_fmt::detect_language(path))
        .unwrap_or(Language::Html)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn language() {
        let mut extensions = BTreeMap::new();
        extensions.insert("tpl".into(), Language::Jinja);
        let config = PluginOptions {
            format: Default::default(),
            extensions,
        };

        assert_eq!(select_language("test.tpl", &config), Language::Jinja);
        assert_eq!(select_language("test.svelte", &config), Language::Svelte);
        assert_eq!(select_language("plain.txt", &config), Language::Html);
    }
}
