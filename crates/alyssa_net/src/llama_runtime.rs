use crate::{IntegrationRuntime, Route};
use anyhow::{Context, Result, ensure};
use experts::{
    ChatMessage, ExpertBackend, SimpleModelConfig, SimpleModelParameters, format_gemma4_prompt,
};
use llama_cpp_2::{
    context::params::LlamaContextParams,
    llama_backend::LlamaBackend,
    llama_batch::LlamaBatch,
    model::{LlamaChatMessage, LlamaLoraAdapter, LlamaModel, params::LlamaModelParams},
    sampling::LlamaSampler,
};
use std::{
    collections::BTreeMap,
    num::NonZeroU32,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

struct LocalExpertBackend<'a> {
    backend: &'a LlamaBackend,
    adapter: Option<LlamaLoraAdapter>,
    model: Rc<LlamaModel>,
    config: SimpleModelConfig,
    template: Option<String>,
}

impl ExpertBackend for LocalExpertBackend<'_> {
    fn initialize_lora(&mut self, config: &SimpleModelConfig) -> Result<()> {
        if self.adapter.is_some() {
            return Ok(());
        }
        ensure!(
            Path::new(&config.lora_path).is_file(),
            "LoRA ausente: {}",
            config.lora_path
        );
        let model = Rc::get_mut(&mut self.model).context("LoRA requer um modelo dedicado")?;
        self.adapter = Some(model.lora_adapter_init(&config.lora_path)?);
        Ok(())
    }

    fn chat_template(&self) -> Option<&str> {
        self.template.as_deref()
    }

    fn format_chat(&self, messages: &[ChatMessage]) -> Result<String> {
        let template = self.model.chat_template(None)?;
        let messages = messages
            .iter()
            .map(|message| LlamaChatMessage::new(message.role.clone(), message.content.clone()))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(self.model.apply_chat_template(&template, &messages, true)?)
    }

    // Each generation creates and drops a private context, including its KV cache.
    fn clear_kv_cache(&mut self) {}

    fn generate_raw(
        &mut self,
        prompt: &str,
        params: &SimpleModelParameters,
        mut stream: Option<&mut dyn FnMut(&str)>,
    ) -> Result<String> {
        let start = Instant::now();
        let context_size = u32::try_from(self.config.n_ctx)
            .ok()
            .and_then(NonZeroU32::new)
            .context("n_ctx inválido")?;
        let batch_size = u32::try_from(self.config.n_batch)
            .ok()
            .filter(|&size| size > 0)
            .context("n_batch inválido")?;
        let context_params = LlamaContextParams::default()
            .with_n_ctx(Some(context_size))
            .with_n_batch(batch_size);
        let mut context = self.model.new_context(self.backend, context_params)?;
        // Legacy ExpertBase disabled application of LoRA during generation.
        let vocab = self.model.vocab();
        let tokens = vocab.tokenize(prompt.as_bytes(), true, true);
        ensure!(!tokens.is_empty(), "Prompt vazio");
        ensure!(
            tokens.len() < context.n_ctx() as usize,
            "Prompt excede o contexto do modelo"
        );
        let available = context.n_ctx() as usize - tokens.len();
        let max_tokens = usize::try_from(params.max_tokens)
            .unwrap_or(0)
            .min(available);
        let mut batch = LlamaBatch::new(context.n_batch() as usize, 1);
        let chunk_size = context.n_batch() as usize;
        let timeout =
            (params.timeout_ms > 0).then(|| Duration::from_millis(params.timeout_ms as u64));
        let timed_out = || timeout.is_some_and(|limit| start.elapsed() >= limit);
        for (chunk_index, chunk) in tokens.chunks(chunk_size).enumerate() {
            ensure!(!timed_out(), "Tempo limite de geração atingido");
            batch.clear();
            for (offset, &token) in chunk.iter().enumerate() {
                let position = chunk_index * chunk_size + offset;
                batch.add(token, position as i32, &[0], position + 1 == tokens.len())?;
            }
            context.decode(&mut batch)?;
        }

        let mut samplers = Vec::new();
        if !params.grammar.is_empty() {
            samplers.push(LlamaSampler::grammar(
                &self.model,
                &params.grammar,
                &params.grammar_root,
            )?);
        }
        if params.temperature <= 0.0 {
            samplers.push(LlamaSampler::greedy());
        } else {
            samplers.push(LlamaSampler::top_p(params.top_p as f32, 1));
            samplers.push(LlamaSampler::temp(params.temperature as f32));
            samplers.push(LlamaSampler::dist(u32::MAX));
        }
        let mut sampler = LlamaSampler::chain_simple(samplers);
        let mut output = String::new();
        let mut pending = Vec::new();
        for index in 0..max_tokens {
            if timed_out() {
                break;
            }
            let token = sampler.sample(&context, -1);
            if vocab.is_eog(token) {
                break;
            }
            sampler.accept(token);
            pending.extend(vocab.token_to_piece(token, false, None));
            append_complete_utf8(&mut pending, &mut output, &mut stream);
            if index + 1 < max_tokens {
                batch.clear();
                batch.add(token, (tokens.len() + index) as i32, &[0], true)?;
                context.decode(&mut batch)?;
            }
        }
        if !pending.is_empty() {
            let tail = String::from_utf8_lossy(&pending);
            if let Some(callback) = stream {
                callback(&tail);
            }
            output.push_str(&tail);
        }
        Ok(output)
    }
}

fn append_complete_utf8(
    pending: &mut Vec<u8>,
    output: &mut String,
    stream: &mut Option<&mut dyn FnMut(&str)>,
) {
    loop {
        let (valid, invalid) = match std::str::from_utf8(pending) {
            Ok(_) => (pending.len(), None),
            Err(error) => (error.valid_up_to(), error.error_len()),
        };
        if valid > 0 {
            let text = String::from_utf8_lossy(&pending[..valid]);
            if let Some(callback) = stream.as_deref_mut() {
                callback(&text);
            }
            output.push_str(&text);
            pending.drain(..valid);
        }
        let Some(invalid) = invalid else {
            break;
        };
        if let Some(callback) = stream.as_deref_mut() {
            callback("�");
        }
        output.push('�');
        pending.drain(..invalid);
    }
}

/// Concrete local inference implementation, sharing model weights for equal GGUF paths.
pub struct LlamaRuntime<'a> {
    backend: &'a LlamaBackend,
    configs: BTreeMap<String, SimpleModelConfig>,
    instances: BTreeMap<String, LocalExpertBackend<'a>>,
    models: BTreeMap<String, Rc<LlamaModel>>,
    base_expert: String,
    gpu_layers: u32,
    router_grammar: String,
    final_history: Vec<ChatMessage>,
    tool_resolver: Option<Box<dyn FnMut(String) -> Result<String> + 'a>>,
}

impl<'a> LlamaRuntime<'a> {
    pub fn new(
        backend: &'a LlamaBackend,
        configs: &[SimpleModelConfig],
        gpu_layers: u32,
        router_grammar: String,
    ) -> Result<Self> {
        let base_expert = configs
            .iter()
            .find(|config| config.id != "alyssa" && config.id != "gameplayModel")
            .context("Configuração do modelo base ausente")?
            .id
            .clone();
        Ok(Self {
            backend,
            configs: configs
                .iter()
                .map(|config| (config.id.clone(), config.clone()))
                .collect(),
            instances: BTreeMap::new(),
            models: BTreeMap::new(),
            base_expert,
            gpu_layers,
            router_grammar,
            final_history: Vec::new(),
            tool_resolver: None,
        })
    }

    pub fn set_tool_resolver(&mut self, resolver: impl FnMut(String) -> Result<String> + 'a) {
        self.tool_resolver = Some(Box::new(resolver));
    }

    fn instance(&mut self, id: &str) -> Result<&mut LocalExpertBackend<'a>> {
        if !self.instances.contains_key(id) {
            let config = self
                .configs
                .get(id)
                .with_context(|| format!("Expert desconhecido: {id}"))?
                .clone();
            ensure!(
                Path::new(&config.model_path).is_file(),
                "Modelo GGUF ausente: {}",
                config.model_path
            );
            let params = LlamaModelParams::default().with_n_gpu_layers(self.gpu_layers);
            let model = if config.use_lora && !config.lora_path.is_empty() {
                Rc::new(LlamaModel::load_from_file(
                    self.backend,
                    &config.model_path,
                    &params,
                )?)
            } else if let Some(model) = self.models.get(&config.model_path) {
                Rc::clone(model)
            } else {
                let model = Rc::new(LlamaModel::load_from_file(
                    self.backend,
                    &config.model_path,
                    &params,
                )?);
                self.models
                    .insert(config.model_path.clone(), Rc::clone(&model));
                model
            };
            let template = model
                .chat_template(None)
                .ok()
                .and_then(|template| template.to_string().ok());
            self.instances.insert(
                id.into(),
                LocalExpertBackend {
                    backend: self.backend,
                    adapter: None,
                    model,
                    config,
                    template,
                },
            );
        }
        self.instances
            .get_mut(id)
            .context("Contexto do especialista ausente")
    }
}

impl IntegrationRuntime for LlamaRuntime<'_> {
    fn expert_backend(&mut self, id: &str) -> Result<&mut dyn ExpertBackend> {
        Ok(self.instance(id)?)
    }

    fn route(&mut self, input: &str) -> Result<Route> {
        if self.router_grammar.is_empty() {
            return Ok(Route::Committee);
        }
        let prompt = format!(
            "<start_of_turn>user\nVocê é o roteador da Alyssa. Classifique a mensagem do usuário na rota que produz a melhor resposta:\n- direto: pergunta ou papo comum que a Alyssa responde bem sozinha\n- emocional: carga emocional forte (desabafo, tristeza, briga, euforia)\n- analitico: raciocínio técnico ou decisão complexa\n- criativo: pedido de criação (história, ideia, brainstorm)\n- memoria: referência a conversas ou fatos passados\n- comite: ambíguo ou pesado, precisa de várias perspectivas\n\nMensagem: \"{input}\"<end_of_turn>\n<start_of_turn>model\n"
        );
        let params = SimpleModelParameters {
            temperature: 0.1,
            max_tokens: 12,
            timeout_ms: 5000,
            grammar: self.router_grammar.clone(),
            ..Default::default()
        };
        let id = self.base_expert.clone();
        let response = self.instance(&id)?.generate_raw(&prompt, &params, None)?;
        let route = response
            .split_once("[ROTA] ")
            .map(|(_, route)| route.trim());
        Ok(match route {
            Some("direto") => Route::Direct,
            Some("memoria") => Route::Memory,
            Some("emocional") => Route::Emotional,
            Some("analitico") => Route::Analytical,
            Some("criativo") => Route::Creative,
            _ => Route::Committee,
        })
    }

    fn generate_final(
        &mut self,
        config: &SimpleModelConfig,
        prompt: &str,
        raw_input: &str,
    ) -> Result<String> {
        let mut messages = Vec::new();
        if !config.system_prompt.is_empty() {
            messages.push(ChatMessage::new("system", &config.system_prompt));
        }
        messages.extend(self.final_history.iter().cloned());
        messages.push(ChatMessage::new("user", prompt));
        let backend = self.instance(&config.id)?;
        let formatted = if backend
            .chat_template()
            .is_some_and(|template| template.contains("<|turn>"))
        {
            format_gemma4_prompt(&messages)
        } else {
            backend.format_chat(&messages)?
        };
        let response = backend.generate_raw(&formatted, &config.params, None)?;
        if !response.trim().is_empty() && !response.trim_start().starts_with("Erro:") {
            self.final_history.push(ChatMessage::new("user", raw_input));
            self.final_history
                .push(ChatMessage::new("assistant", &response));
            let excess = self.final_history.len().saturating_sub(50);
            self.final_history.drain(..excess);
        }
        Ok(response)
    }

    fn generate_fallback(&mut self, prompt: &str) -> Result<String> {
        let params = SimpleModelParameters {
            temperature: 0.7,
            top_p: 0.9,
            max_tokens: 160,
            timeout_ms: 15000,
            ..Default::default()
        };
        let id = self.base_expert.clone();
        let response = self.instance(&id)?.generate_raw(prompt, &params, None)?;
        if response.trim().is_empty() {
            Ok("Desculpa, deu ruim aqui no meu processamento. Tenta de novo?".into())
        } else {
            Ok(response.trim().into())
        }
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
