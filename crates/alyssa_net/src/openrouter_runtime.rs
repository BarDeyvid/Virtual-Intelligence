use crate::{IntegrationRuntime, Route};
use anyhow::{Context, Result, bail, ensure};
use experts::{ChatMessage, ExpertBackend, SimpleModelConfig};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
    thread,
    time::Duration,
};
use ureq::{
    Agent,
    tls::{TlsConfig, TlsProvider},
};

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct OpenRouterConfig {
    pub base_url: String,
    pub model: String,
    pub api_key_env: String,
    pub timeout_seconds: u64,
    pub idle_timeout_seconds: u64,
    pub streaming: bool,
    pub max_retries: usize,
    pub app_name: String,
}

impl Default for OpenRouterConfig {
    fn default() -> Self {
        Self {
            base_url: "https://openrouter.ai/api/v1".into(),
            model: String::new(),
            api_key_env: "OPENROUTER_API_KEY".into(),
            timeout_seconds: 120,
            idle_timeout_seconds: 30,
            streaming: true,
            max_retries: 2,
            app_name: "Alyssa".into(),
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct OpenRouterResult {
    pub text: String,
    pub request_id: String,
    pub model: String,
    pub finish_reason: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub cost: f64,
}

impl OpenRouterConfig {
    pub fn from_file(path: impl AsRef<Path>) -> Result<Option<Self>> {
        let root: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
        match root["llm"]["provider"].as_str().unwrap_or("local") {
            "local" => Ok(None),
            "openrouter" => Ok(Some(serde_json::from_value(
                root["llm"]["openrouter"].clone(),
            )?)),
            _ => bail!("llm.provider deve ser 'local' ou 'openrouter'"),
        }
    }
}

pub struct OpenRouterRuntime<'a> {
    config: OpenRouterConfig,
    agent: Agent,
    key: String,
    history: Vec<ChatMessage>,
    tool_resolver: Option<Box<dyn FnMut(String) -> Result<String> + 'a>>,
}

impl<'a> OpenRouterRuntime<'a> {
    pub fn new(config: OpenRouterConfig, env_path: impl AsRef<Path>) -> Result<Self> {
        let key = read_key(&config.api_key_env, env_path.as_ref())
            .with_context(|| format!("Chave OpenRouter não encontrada: {}", config.api_key_env))?;
        Self::with_key(config, key)
    }

    pub fn with_key(mut config: OpenRouterConfig, key: String) -> Result<Self> {
        ensure!(!key.trim().is_empty(), "Chave OpenRouter vazia");
        ensure!(
            !config.model.is_empty(),
            "ID de modelo OpenRouter não configurado"
        );
        config.max_retries = config.max_retries.min(5);
        let agent = Agent::config_builder()
            .tls_config(
                TlsConfig::builder()
                    .provider(TlsProvider::NativeTls)
                    .build(),
            )
            .timeout_global(Some(Duration::from_secs(config.timeout_seconds.max(1))))
            .timeout_per_read(Some(Duration::from_secs(
                config.idle_timeout_seconds.max(1),
            )))
            .timeout_connect(Some(Duration::from_secs(20)))
            .build()
            .new_agent();
        Ok(Self {
            config,
            agent,
            key,
            history: Vec::new(),
            tool_resolver: None,
        })
    }

    pub fn set_tool_resolver(&mut self, resolver: impl FnMut(String) -> Result<String> + 'a) {
        self.tool_resolver = Some(Box::new(resolver));
    }

    pub fn generate(
        &self,
        config: &SimpleModelConfig,
        input: &str,
        history: &[ChatMessage],
        mut stream: Option<&mut dyn FnMut(&str)>,
    ) -> Result<OpenRouterResult> {
        let user_input = if config.role_instruction.is_empty() {
            input.into()
        } else {
            format!("[ROLE]: {}\n{input}", config.role_instruction)
        };
        let mut messages = Vec::new();
        if !config.system_prompt.is_empty() {
            messages.push(json!({"role":"system", "content":config.system_prompt}));
        }
        for message in history
            .iter()
            .filter(|message| !message.role.is_empty() && !message.content.trim().is_empty())
        {
            messages.push(json!({"role":message.role, "content":message.content}));
        }
        messages.push(json!({"role":"user", "content":user_input}));
        let streaming = self.config.streaming && stream.is_some();
        let mut request = json!({"model": self.config.model, "messages": messages, "temperature": config.params.temperature, "top_p": config.params.top_p, "max_tokens": config.params.max_tokens, "stream": streaming});
        if streaming {
            request["stream_options"] = json!({"include_usage":true});
        }
        let url = format!(
            "{}/chat/completions",
            self.config.base_url.trim_end_matches('/')
        );
        for attempt in 0..=self.config.max_retries {
            let result = self
                .agent
                .post(&url)
                .header("Authorization", &format!("Bearer {}", self.key))
                .header("X-OpenRouter-Title", &self.config.app_name)
                .send_json(&request);
            let mut response = match result {
                Ok(response) => response,
                Err(error) => {
                    let transient = match &error {
                        ureq::Error::StatusCode(code) => *code == 429 || *code >= 500,
                        ureq::Error::Timeout(_)
                        | ureq::Error::Io(_)
                        | ureq::Error::ConnectionFailed => true,
                        _ => false,
                    };
                    if transient && attempt < self.config.max_retries {
                        thread::sleep(Duration::from_millis(250 << attempt));
                        continue;
                    }
                    return Err(error).context("OpenRouter request failed");
                }
            };
            let mut result = OpenRouterResult::default();
            if streaming {
                let reader = BufReader::new(response.body_mut().as_reader());
                for line in reader.lines() {
                    let line = line?;
                    let Some(data) = line.strip_prefix("data:") else {
                        continue;
                    };
                    let data = data.trim();
                    if data == "[DONE]" {
                        break;
                    }
                    if data.is_empty() {
                        continue;
                    }
                    let value: Value = serde_json::from_str(data)?;
                    consume_response(&value, &mut result, true, &mut stream)?;
                }
            } else {
                let value: Value = response.body_mut().read_json()?;
                consume_response(&value, &mut result, false, &mut stream)?;
            }
            ensure!(
                !result.text.trim().is_empty(),
                "OpenRouter retornou uma resposta vazia (finish_reason={})",
                result.finish_reason
            );
            return Ok(result);
        }
        unreachable!("at least one request attempt")
    }
}

impl IntegrationRuntime for OpenRouterRuntime<'_> {
    fn expert_backend(&mut self, _: &str) -> Result<&mut dyn ExpertBackend> {
        bail!("OpenRouter usa o modo direto")
    }
    fn route(&mut self, _: &str) -> Result<Route> {
        Ok(Route::Direct)
    }
    fn generate_final(
        &mut self,
        config: &SimpleModelConfig,
        prompt: &str,
        raw_input: &str,
    ) -> Result<String> {
        let result = self.generate(config, prompt, &self.history, None)?;
        self.history.push(ChatMessage::new("user", raw_input));
        self.history
            .push(ChatMessage::new("assistant", &result.text));
        let excess = self.history.len().saturating_sub(50);
        self.history.drain(..excess);
        Ok(result.text)
    }
    fn generate_fallback(&mut self, _: &str) -> Result<String> {
        bail!("Nenhum modelo local configurado")
    }
    fn resolve_tool_calls(&mut self, response: String) -> Result<String> {
        if let Some(resolver) = &mut self.tool_resolver {
            resolver(response)
        } else {
            Ok(response)
        }
    }
    fn clear_kv_cache(&mut self) {}
}

fn consume_response(
    value: &Value,
    result: &mut OpenRouterResult,
    streaming: bool,
    stream: &mut Option<&mut dyn FnMut(&str)>,
) -> Result<()> {
    ensure!(value["error"].is_null(), "OpenRouter retornou um erro");
    if let Some(id) = value["id"].as_str() {
        result.request_id = id.into();
    }
    if let Some(model) = value["model"].as_str() {
        result.model = model.into();
    }
    let usage = &value["usage"];
    if let Some(tokens) = usage["prompt_tokens"].as_u64() {
        result.prompt_tokens = tokens;
    }
    if let Some(tokens) = usage["completion_tokens"].as_u64() {
        result.completion_tokens = tokens;
    }
    if let Some(tokens) = usage["total_tokens"].as_u64() {
        result.total_tokens = tokens;
    }
    if let Some(cost) = usage["cost"].as_f64() {
        result.cost = cost;
    }
    let choice = &value["choices"][0];
    if let Some(reason) = choice["finish_reason"].as_str() {
        result.finish_reason = reason.into();
    }
    let message = if streaming { "delta" } else { "message" };
    if let Some(text) = choice[message]["content"].as_str() {
        result.text.push_str(text);
        if let Some(callback) = stream.as_deref_mut() {
            callback(text);
        }
    }
    Ok(())
}

fn read_key(name: &str, env_path: &Path) -> Option<String> {
    if let Ok(value) = std::env::var(name) {
        if !value.trim().is_empty() {
            return Some(value);
        }
    }
    let contents = fs::read_to_string(env_path).ok()?;
    for line in contents.lines() {
        let line = line.trim();
        let line = line.strip_prefix("export ").unwrap_or(line).trim();
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != name {
            continue;
        }
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .or_else(|| {
                value
                    .strip_prefix('\'')
                    .and_then(|value| value.strip_suffix('\''))
            })
            .unwrap_or_else(|| value.split(" #").next().unwrap_or(value))
            .trim();
        if !value.is_empty() {
            return Some(value.into());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    #[test]
    fn streamed_chunks_preserve_text_and_usage() {
        let mut result = OpenRouterResult::default();
        let mut output = String::new();
        let mut callback = |chunk: &str| output.push_str(chunk);
        let mut stream: Option<&mut dyn FnMut(&str)> = Some(&mut callback);
        consume_response(
            &json!({"id":"request-1","model":"example","choices":[{"delta":{"content":"Olá"}}]}),
            &mut result,
            true,
            &mut stream,
        )
        .unwrap();
        consume_response(
            &json!({"choices":[{"delta":{"content":" Alyssa"},"finish_reason":"stop"}]}),
            &mut result,
            true,
            &mut stream,
        )
        .unwrap();
        consume_response(&json!({"choices":[],"usage":{"prompt_tokens":3,"completion_tokens":2,"total_tokens":5}}), &mut result, true, &mut stream).unwrap();
        assert_eq!(result.text, "Olá Alyssa");
        assert_eq!(output, result.text);
        assert_eq!(result.total_tokens, 5);
        assert_eq!(result.finish_reason, "stop");
    }

    #[test]
    fn non_streamed_response_and_service_errors() {
        let mut result = OpenRouterResult::default();
        consume_response(
            &json!({"choices":[{"message":{"content":"Resposta"},"finish_reason":"stop"}]}),
            &mut result,
            false,
            &mut None,
        )
        .unwrap();
        assert_eq!(result.text, "Resposta");
        assert!(
            consume_response(
                &json!({"error":{"message":"service error"}}),
                &mut result,
                false,
                &mut None
            )
            .is_err()
        );
    }

    #[test]
    fn request_uses_chat_completions_and_parses_local_response() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let server = thread::spawn(move || -> Result<Value> {
            let (mut socket, _) = listener.accept()?;
            socket.set_read_timeout(Some(Duration::from_secs(3)))?;
            let mut reader = BufReader::new(&mut socket);
            let mut line = String::new();
            reader.read_line(&mut line)?;
            assert!(line.starts_with("POST /api/v1/chat/completions"));
            let mut length = 0;
            loop {
                line.clear();
                if reader.read_line(&mut line)? == 0 || line == "\r\n" {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    if name.eq_ignore_ascii_case("content-length") {
                        length = value.trim().parse()?;
                    }
                }
            }
            let mut bytes = vec![0; length];
            reader.read_exact(&mut bytes)?;
            let request = serde_json::from_slice(&bytes)?;
            let body = r#"{"id":"local","choices":[{"message":{"content":"resposta local"},"finish_reason":"stop"}]}"#;
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )?;
            Ok(request)
        });
        let runtime = OpenRouterRuntime::with_key(
            OpenRouterConfig {
                base_url: format!("http://{address}/api/v1"),
                model: "mock".into(),
                timeout_seconds: 3,
                max_retries: 0,
                ..Default::default()
            },
            "fake-test-key".into(),
        )?;
        let response = runtime.generate(&SimpleModelConfig::default(), "teste local", &[], None)?;
        let request = server.join().expect("mock server panicked")?;
        assert_eq!(request["model"], "mock");
        assert_eq!(request["messages"][0]["content"], "teste local");
        assert_eq!(response.text, "resposta local");
        Ok(())
    }
}
