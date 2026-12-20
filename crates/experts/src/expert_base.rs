use crate::{SimpleModelConfig, SimpleModelParameters};
use anyhow::Result;
use embedder::Embedder;
use fusion::ExpertContribution;
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

impl ChatMessage {
    pub fn new(role: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
        }
    }
}

/// Model operations supplied by the inference core, with exclusive access to its context.
pub trait ExpertBackend {
    fn initialize_lora(&mut self, config: &SimpleModelConfig) -> Result<()>;
    fn chat_template(&self) -> Option<&str>;
    fn format_chat(&self, messages: &[ChatMessage]) -> Result<String>;
    fn clear_kv_cache(&mut self);
    fn generate_raw(
        &mut self,
        prompt: &str,
        params: &SimpleModelParameters,
        stream: Option<&mut dyn FnMut(&str)>,
    ) -> Result<String>;
}

pub trait IExpert {
    fn initialize(&self, backend: &mut dyn ExpertBackend) -> Result<()>;
    fn config(&self) -> &SimpleModelConfig;
    fn id(&self) -> &str {
        &self.config().id
    }
    fn history(&self) -> &[ChatMessage];
    fn clear_history(&mut self);
    fn run(
        &self,
        input: &str,
        backend: &mut dyn ExpertBackend,
        history: &[ChatMessage],
        metrics: &str,
        stream: Option<&mut dyn FnMut(&str)>,
    ) -> Result<String>;
    fn get_contribution(
        &self,
        input: &str,
        backend: &mut dyn ExpertBackend,
        embedder: Option<&Embedder>,
        history: &[ChatMessage],
        metrics: &str,
        stream: Option<&mut dyn FnMut(&str)>,
    ) -> ExpertContribution {
        let response = match self.run(input, backend, history, metrics, stream) {
            Ok(raw) => parse_expert_signal(&raw, self.id()),
            Err(error) => {
                eprintln!("[Expert {}] {error:#}", self.id());
                parse_expert_signal("", self.id())
            }
        };
        let embedding = embedder
            .and_then(|embedder| match embedder.generate_embedding(&response) {
                Ok(embedding) => Some(embedding),
                Err(error) => {
                    eprintln!("Erro ao calcular embedding para {}: {error}", self.id());
                    None
                }
            })
            .unwrap_or_default();
        ExpertContribution {
            expert_id: self.id().into(),
            source: self.id().into(),
            weight: 0.0,
            response,
            embedding,
        }
    }
}

pub struct ExpertBase {
    config: SimpleModelConfig,
    history: Vec<ChatMessage>,
}

impl ExpertBase {
    pub fn new(config: SimpleModelConfig) -> Self {
        Self {
            config,
            history: Vec::new(),
        }
    }

    /// Store completed interactions explicitly, outside isolated committee execution.
    pub fn remember_interaction(&mut self, user: &str, assistant: &str) {
        self.history.push(ChatMessage::new("user", user));
        self.history.push(ChatMessage::new("assistant", assistant));
    }
}

impl IExpert for ExpertBase {
    fn initialize(&self, backend: &mut dyn ExpertBackend) -> Result<()> {
        if self.config.use_lora && !self.config.lora_path.is_empty() {
            backend.initialize_lora(&self.config)?;
        }
        Ok(())
    }

    fn config(&self) -> &SimpleModelConfig {
        &self.config
    }
    fn history(&self) -> &[ChatMessage] {
        &self.history
    }
    fn clear_history(&mut self) {
        self.history.clear();
    }

    fn run(
        &self,
        input: &str,
        backend: &mut dyn ExpertBackend,
        history: &[ChatMessage],
        metrics: &str,
        stream: Option<&mut dyn FnMut(&str)>,
    ) -> Result<String> {
        let mut system_prompt = self.config.system_prompt.clone();
        if !metrics.is_empty() {
            system_prompt
                .push_str("\n[HARDWARE: Temp=60C (Normal/Frio), Max=130C. Uso=5.7% (Ocioso)]:\n");
            system_prompt.push_str(metrics);
        }
        let mut messages = Vec::new();
        if !system_prompt.is_empty() {
            messages.push(ChatMessage::new("system", system_prompt));
        }
        // Every expert sees a private snapshot of the four most recent messages.
        let recent = &history[history.len().saturating_sub(4)..];
        messages.extend_from_slice(recent);
        let input = if self.config.role_instruction.is_empty() {
            input.to_owned()
        } else {
            format!("[ROLE]: {}\n{input}", self.config.role_instruction)
        };
        messages.push(ChatMessage::new("user", input));

        backend.clear_kv_cache();
        let result = (|| {
            let prompt = if backend
                .chat_template()
                .is_some_and(|template| template.contains("<|turn>"))
            {
                format_gemma4_prompt(&messages)
            } else {
                backend.format_chat(&messages)?
            };
            anyhow::ensure!(
                !prompt.is_empty(),
                "Erro ao processar template de conversa."
            );
            backend.generate_raw(&prompt, &self.config.params, stream)
        })();
        backend.clear_kv_cache();
        result
    }
}

pub fn format_gemma4_prompt(messages: &[ChatMessage]) -> String {
    let mut prompt = String::new();
    for message in messages {
        let role = match message.role.as_str() {
            "" => "user",
            "assistant" => "model",
            role => role,
        };
        prompt.push_str(&format!("<|turn>{role}\n{}<turn|>\n", message.content));
    }
    prompt.push_str("<|turn>model\n");
    prompt
}

pub fn parse_expert_signal(raw: &str, expert_id: &str) -> String {
    if raw.is_empty() {
        return "[VAZIO] Sem resposta do especialista".into();
    }
    static EMOTIONAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\[SINAL\]\s*(\w+)\s*\[CONFIANÇA\]\s*(\d+\.?\d*)\s*\[(?:JUSTIFICATIVA|CONTEXTO)\]\s*(.+)").expect("valid signal regex")
    });
    static ANALYTICAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\[SINAL\]\s*(\w+)\s*\[CONFIANÇA\]\s*(\d+\.?\d*)\s*\[(?:PADRÃO|ANÁLISE|CONTEXTO)\]\s*(.+)").expect("valid signal regex")
    });
    static MEMORY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\[FATO\]\s*(.+?)\s*\[CONFIANÇA\]\s*(\d+\.?\d*)\s*\[CONTEXTO\]\s*(.+)")
            .expect("valid signal regex")
    });
    static INTROSPECTIVE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\[(?:INTROSPECÇÃO|REFLEXÃO|INSIGHT)\]\s*(.+)").expect("valid signal regex")
    });
    static GAMEPLAY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\[AÇÃO\]\s*(\w+)\s*(.*?)\s*\[CONFIANÇA\]\s*(\d+\.?\d*)\s*\[CONTEXTO\]\s*(.+)")
            .expect("valid signal regex")
    });
    static GENERIC: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\[[\w\s]+\].+").expect("valid signal regex"));
    static CONFIDENCE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:confiança|confidence|score|score:|prob|probabilidade)[\s:]*(\d+\.?\d*)")
            .expect("valid signal regex")
    });
    let pattern = match expert_id {
        "emotionalModel" => Some(&*EMOTIONAL),
        "analyticalModel" => Some(&*ANALYTICAL),
        "memoryModel" => Some(&*MEMORY),
        "introspectiveModel" => Some(&*INTROSPECTIVE),
        "gameplayModel" => Some(&*GAMEPLAY),
        _ => None,
    };
    if let Some(found) = pattern.and_then(|re| re.find(raw)) {
        return found.as_str().into();
    }
    if expert_id == "gameplayModel" {
        return "[AÇÃO] esperar [CONFIANÇA] 0 [CONTEXTO] resposta malformada, aguardando".into();
    }
    if let Some(found) = GENERIC.find(raw) {
        return found.as_str().into();
    }
    if let Some(captures) = CONFIDENCE.captures(raw) {
        return format!(
            "[SINAL] {expert_id} [CONFIANÇA] {} [RESPOSTA] {raw}",
            &captures[1]
        );
    }
    if raw.len() > 200 {
        let boundary = raw.floor_char_boundary(200);
        return format!("{}...", &raw[..boundary]);
    }
    raw.into()
}
