use anyhow::{Context, Result};
use serde::Deserialize;
use std::{fs, path::Path};

pub const EXPERT_CONFIG_FILE: &str = "config/ConfigsLLM.json";

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct SimpleModelParameters {
    #[serde(rename = "temperatura")]
    pub temperature: f64,
    pub top_p: f64,
    pub max_tokens: i32,
    pub timeout_ms: i32,
    pub grammar: String,
    pub grammar_file: String,
    pub grammar_root: String,
}

impl Default for SimpleModelParameters {
    fn default() -> Self {
        Self {
            temperature: 0.8,
            top_p: 1.0,
            max_tokens: 512,
            timeout_ms: 0,
            grammar: String::new(),
            grammar_file: String::new(),
            grammar_root: "root".into(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct SimpleModelConfig {
    pub id: String,
    pub model_path: String,
    pub system_prompt: String,
    pub role_instruction: String,
    #[serde(rename = "usa_LoRA")]
    pub use_lora: bool,
    pub lora_path: String,
    #[serde(rename = "parametros")]
    pub params: SimpleModelParameters,
    pub n_ctx: i32,
    pub n_batch: i32,
}

impl Default for SimpleModelConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            model_path: String::new(),
            system_prompt: String::new(),
            role_instruction: String::new(),
            use_lora: false,
            lora_path: String::new(),
            params: SimpleModelParameters::default(),
            n_ctx: 8192,
            n_batch: 8192,
        }
    }
}

#[derive(Deserialize)]
struct ModelConfigs {
    #[serde(default)]
    models: Vec<SimpleModelConfig>,
}

pub fn load_config(path: impl AsRef<Path>) -> Result<Vec<SimpleModelConfig>> {
    let path = path.as_ref();
    let contents =
        fs::read_to_string(path).with_context(|| format!("Erro ao ler {}", path.display()))?;
    let mut configs: ModelConfigs = serde_json::from_str(&contents)
        .with_context(|| format!("Erro ao carregar config {}", path.display()))?;
    let project_dir = path
        .parent()
        .and_then(Path::parent)
        .unwrap_or(Path::new("."));
    for config in &mut configs.models {
        if !config.params.grammar_file.is_empty() {
            let grammar_file = Path::new(&config.params.grammar_file);
            let configured_path = if grammar_file.is_absolute() || grammar_file.exists() {
                grammar_file.to_owned()
            } else {
                project_dir.join(grammar_file)
            };
            match fs::read_to_string(&configured_path) {
                Ok(grammar) => config.params.grammar = grammar,
                Err(error) => eprintln!(
                    "ERRO: grammar_file não encontrado para {}: {error}",
                    config.id
                ),
            }
        }
    }
    Ok(configs.models)
}
