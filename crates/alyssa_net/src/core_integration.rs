use crate::{
    PromptContext, augment_input, detect_emotion_with_heuristics, is_small_talk,
    strip_response_tags,
};
use anyhow::{Result, ensure};
use companion::{Personality, load_personality};
use embedder::Embedder;
use endocrine_emotion::EndocrineSystem;
use experts::{ExpertBackend, IExpert, SimpleModelConfig};
use fusion::{
    ExpertContribution, WeightedFusion, apply_topk_gating, calculate_committee_coherence,
};
use memory::{AlyssaMemoryManager, HybridMemoryResult};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Direct,
    Memory,
    Emotional,
    Analytical,
    Creative,
    Committee,
}

/// Platform/model operations consumed by the Rust orchestration layer.
pub trait IntegrationRuntime {
    fn expert_backend(&mut self, id: &str) -> Result<&mut dyn ExpertBackend>;
    fn route(&mut self, input: &str) -> Result<Route>;
    fn generate_final(
        &mut self,
        config: &SimpleModelConfig,
        prompt: &str,
        raw_input: &str,
    ) -> Result<String>;
    fn generate_fallback(&mut self, prompt: &str) -> Result<String>;
    fn resolve_tool_calls(&mut self, response: String) -> Result<String>;
    fn clear_kv_cache(&mut self);
}

pub struct CoreIntegration<'a> {
    configs: Vec<String>,
    experts: BTreeMap<String, Box<dyn IExpert>>,
    final_config: SimpleModelConfig,
    pub personality: Personality,
    pub endocrine: EndocrineSystem,
    pub memory: Option<AlyssaMemoryManager<'a>>,
    embedder: Option<&'a Embedder>,
    pub router_adaptive: bool,
    pub remote_direct: bool,
    personality_file: Option<(PathBuf, Option<SystemTime>)>,
}

impl<'a> CoreIntegration<'a> {
    pub fn new(
        final_config: SimpleModelConfig,
        personality: Personality,
        memory: Option<AlyssaMemoryManager<'a>>,
        embedder: Option<&'a Embedder>,
    ) -> Result<Self> {
        ensure!(
            final_config.id == "alyssa",
            "Configuração do modelo final ausente"
        );
        Ok(Self {
            configs: Vec::new(),
            experts: BTreeMap::new(),
            final_config,
            personality,
            endocrine: EndocrineSystem::new(),
            memory,
            embedder,
            router_adaptive: false,
            remote_direct: false,
            personality_file: None,
        })
    }

    pub fn watch_personality(&mut self, path: impl AsRef<Path>) {
        let path = path.as_ref();
        self.personality = load_personality(path);
        self.personality_file = Some((
            path.to_owned(),
            path.metadata()
                .and_then(|metadata| metadata.modified())
                .ok(),
        ));
    }

    fn maybe_reload_personality(&mut self) {
        let Some((path, previous)) = &mut self.personality_file else {
            return;
        };
        let Ok(modified) = path.metadata().and_then(|metadata| metadata.modified()) else {
            return;
        };
        if *previous != Some(modified) {
            let profile = load_personality(path);
            if profile.loaded {
                self.personality = profile;
            }
            *previous = Some(modified);
        }
    }

    pub fn register_expert(
        &mut self,
        expert: Box<dyn IExpert>,
        runtime: &mut dyn IntegrationRuntime,
    ) -> Result<()> {
        let id = expert.id().to_owned();
        ensure!(
            !id.is_empty() && id != "alyssa",
            "ID inválido de especialista"
        );
        if expert.config().use_lora && !expert.config().lora_path.is_empty() {
            expert.initialize(runtime.expert_backend(&id)?)?;
        }
        if !self.experts.contains_key(&id) {
            self.configs.push(id.clone());
        }
        self.experts.insert(id, expert);
        Ok(())
    }

    pub fn remove_expert(&mut self, id: &str) -> Option<Box<dyn IExpert>> {
        self.configs.retain(|existing| existing != id);
        self.experts.remove(id)
    }

    pub fn has_expert(&self, id: &str) -> bool {
        self.experts.contains_key(id)
    }

    pub fn run_expert_committee(
        &mut self,
        input: &str,
        forced_expert: Option<&str>,
        runtime: &mut dyn IntegrationRuntime,
        metrics: &str,
    ) -> Vec<ExpertContribution> {
        let mut weights = WeightedFusion::rule_based_weights(input, &self.configs);
        let active = if let Some(id) = forced_expert.filter(|id| self.has_expert(id)) {
            weights.insert(id.into(), 1.0);
            [id.to_owned()].into_iter().collect()
        } else {
            apply_topk_gating(&mut weights, None, None)
        };
        let mut contributions = Vec::new();
        for id in self.configs.iter().filter(|id| active.contains(*id)) {
            if let Some(contribution) =
                self.collect_expert(id, input, weights[id], runtime, metrics)
            {
                contributions.push(contribution);
            }
        }
        if contributions.is_empty() {
            if let Some(contribution) =
                self.collect_expert("socialModel", input, 1.0, runtime, metrics)
            {
                contributions.push(contribution);
            }
        }
        let signals: Vec<_> = contributions.iter().map(|c| c.response.as_str()).collect();
        self.endocrine.update_hormone_levels(&signals);
        contributions
    }

    fn collect_expert(
        &self,
        id: &str,
        input: &str,
        weight: f64,
        runtime: &mut dyn IntegrationRuntime,
        metrics: &str,
    ) -> Option<ExpertContribution> {
        let expert = self.experts.get(id)?;
        let backend = match runtime.expert_backend(id) {
            Ok(backend) => backend,
            Err(error) => {
                eprintln!("[Expert {id}] {error:#}");
                return None;
            }
        };
        let mut contribution = expert.get_contribution(
            input,
            backend,
            self.embedder,
            expert.history(),
            metrics,
            None,
        );
        contribution.weight = weight;
        Some(contribution)
    }

    fn relevant_memories(&self, input: &str) -> Vec<HybridMemoryResult> {
        self.memory
            .as_ref()
            .and_then(|manager| match manager.get_hybrid_memories(input) {
                Ok(memories) => Some(memories),
                Err(error) => {
                    eprintln!("[Memória] {error}");
                    None
                }
            })
            .unwrap_or_default()
    }

    pub fn think_with_fusion(
        &mut self,
        input: &str,
        runtime: &mut dyn IntegrationRuntime,
        ambient: &str,
        tools: &str,
        metrics: &str,
    ) -> Result<String> {
        self.maybe_reload_personality();
        self.endocrine.apply_metabolism(Some(0.05));
        let result = self.think_turn(input, runtime, ambient, tools, metrics);
        runtime.clear_kv_cache();
        result
    }

    pub fn generate_proactive_message(
        &mut self,
        reason: &str,
        runtime: &mut dyn IntegrationRuntime,
        ambient: &str,
        tools: &str,
        preferences_path: impl AsRef<Path>,
    ) -> Result<String> {
        self.maybe_reload_personality();
        self.endocrine.apply_metabolism(Some(0.02));
        let context = PromptContext {
            personality: &self.personality,
            endocrine: &self.endocrine,
            ambient,
            tools,
        };
        let mut prompt = context.personality_block();
        prompt.push_str(&self.endocrine.generate_hormonal_system_context());
        prompt.push('\n');
        prompt.push_str(ambient);
        prompt.push_str(tools);
        let preferences = companion::render_preferences_line(preferences_path);
        if !preferences.is_empty() {
            prompt.push_str(&format!("[MEMÓRIA DE GOSTOS] {preferences}\n\n"));
        }
        prompt.push_str(&format!("[INICIATIVA PRÓPRIA] {reason}\n\nEscreva UMA mensagem curta e espontânea, como quem manda mensagem no chat sem ter sido chamada. Não cumprimente como se fosse a primeira conversa do dia e não faça referência a estas instruções."));
        if ["explorar", "ausente", "distrair"]
            .iter()
            .any(|word| reason.contains(word))
        {
            prompt.push_str("\nVocê está entediada/curiosa - sinta-se à vontade para usar ferramentas (como abrir um site ou buscar algo) como parte da sua iniciativa. Use [TOOL_CALL] se quiser fazer algo externo antes de responder.");
        }
        let entry = format!("[iniciativa própria] {reason}");
        let result = runtime
            .generate_final(&self.final_config, &prompt, &entry)
            .and_then(|response| runtime.resolve_tool_calls(response))
            .map(strip_response_tags);
        runtime.clear_kv_cache();
        result
    }

    fn think_turn(
        &mut self,
        input: &str,
        runtime: &mut dyn IntegrationRuntime,
        ambient: &str,
        tools: &str,
        metrics: &str,
    ) -> Result<String> {
        let personality = || {
            PromptContext {
                personality: &self.personality,
                endocrine: &self.endocrine,
                ambient,
                tools,
            }
            .personality_block()
        };
        if self.remote_direct {
            let prompt = format!("{}{tools}[MENSAGEM DO USUÁRIO]\n{input}", personality());
            return self.finish_turn(input, &prompt, runtime, false, false);
        }
        if is_small_talk(input) {
            let prompt = format!(
                "{}{tools}{ambient}[CONVERSA CASUAL] Responda curto e natural, como Alyssa: {input}",
                personality()
            );
            return self.finish_turn(input, &prompt, runtime, false, false);
        }
        let memories = self.relevant_memories(input);
        let augmented = augment_input(input, &memories);
        let route = if self.router_adaptive {
            runtime.route(input).unwrap_or(Route::Committee)
        } else {
            Route::Committee
        };
        if matches!(route, Route::Direct | Route::Memory) {
            let respond_to = if route == Route::Memory {
                &augmented
            } else {
                input
            };
            let prompt = format!(
                "{}{tools}{ambient}[MODO DIRETO] Responda ao usuário: {respond_to}",
                personality()
            );
            return self.finish_turn(input, &prompt, runtime, true, false);
        }
        let forced = match route {
            Route::Emotional => Some("emotionalModel"),
            Route::Analytical => Some("analyticalModel"),
            Route::Creative => Some("creativeModel"),
            _ => None,
        };
        let contributions = self.run_expert_committee(&augmented, forced, runtime, metrics);
        let context = PromptContext {
            personality: &self.personality,
            endocrine: &self.endocrine,
            ambient,
            tools,
        };
        if calculate_committee_coherence(&contributions) < 0.3 {
            let prompt = format!(
                "{}{tools}{ambient}[MODO DIRETO] Responda ao usuário: {input}",
                context.personality_block()
            );
            return self.finish_turn(input, &prompt, runtime, true, false);
        }
        let prompt = context.fused(
            input,
            &contributions,
            &detect_emotion_with_heuristics(input),
            &memories,
        );
        self.finish_turn(input, &prompt, runtime, true, true)
    }

    fn finish_turn(
        &mut self,
        input: &str,
        prompt: &str,
        runtime: &mut dyn IntegrationRuntime,
        save: bool,
        fused: bool,
    ) -> Result<String> {
        let mut response = match runtime.generate_final(&self.final_config, prompt, input) {
            Ok(response) => response,
            Err(_) if fused => runtime.generate_fallback(prompt)?,
            Err(error) => return Err(error),
        };
        if fused && (response.trim_start().is_empty() || response.trim_start().starts_with("Erro:"))
        {
            response = runtime.generate_fallback(prompt)?;
        }
        let response = runtime.resolve_tool_calls(response)?;
        let response = if fused {
            strip_response_tags(response)
        } else {
            response
        };
        if save {
            if let Some(memory) = &mut self.memory {
                memory.process_interaction(input, &response)?;
            }
        }
        Ok(response)
    }
}
