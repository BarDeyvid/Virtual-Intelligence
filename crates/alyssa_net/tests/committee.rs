use alyssa_net::*;
use anyhow::Result;
use companion::Personality;
use experts::{ChatMessage, ExpertBackend, ExpertBase, SimpleModelConfig, SimpleModelParameters};
use memory::{AlyssaMemoryManager, EmotionalAnalyzer, EmotionalAnalyzerConfig};

#[derive(Default)]
struct Backend {
    prompts: Vec<String>,
    resets: usize,
}

impl ExpertBackend for Backend {
    fn initialize_lora(&mut self, _: &SimpleModelConfig) -> Result<()> {
        Ok(())
    }
    fn chat_template(&self) -> Option<&str> {
        Some("<|turn>")
    }
    fn format_chat(&self, messages: &[ChatMessage]) -> Result<String> {
        Ok(experts::format_gemma4_prompt(messages))
    }
    fn clear_kv_cache(&mut self) {
        self.resets += 1;
    }
    fn generate_raw(
        &mut self,
        prompt: &str,
        _: &SimpleModelParameters,
        _: Option<&mut dyn FnMut(&str)>,
    ) -> Result<String> {
        self.prompts.push(prompt.into());
        Ok("[SINAL] happy [CONFIANÇA] 0.9 [CONTEXTO] success".into())
    }
}

#[derive(Default)]
struct Runtime {
    backend: Backend,
    final_prompt: String,
    selected: Vec<String>,
    resets: usize,
    fail_final: bool,
}

impl IntegrationRuntime for Runtime {
    fn expert_backend(&mut self, id: &str) -> Result<&mut dyn ExpertBackend> {
        self.selected.push(id.into());
        Ok(&mut self.backend)
    }
    fn route(&mut self, _: &str) -> Result<Route> {
        Ok(Route::Committee)
    }
    fn generate_final(&mut self, _: &SimpleModelConfig, prompt: &str, _: &str) -> Result<String> {
        self.final_prompt = prompt.into();
        if self.fail_final {
            Ok("Erro: falha".into())
        } else {
            Ok("[RESPOSTA] Oi! [/RESPOSTA]".into())
        }
    }
    fn generate_fallback(&mut self, _: &str) -> Result<String> {
        Ok("[RESPOSTA] fallback [/RESPOSTA]".into())
    }
    fn resolve_tool_calls(&mut self, response: String) -> Result<String> {
        Ok(response)
    }
    fn clear_kv_cache(&mut self) {
        self.resets += 1;
    }
}

fn config(id: &str) -> SimpleModelConfig {
    SimpleModelConfig {
        id: id.into(),
        system_prompt: id.into(),
        ..Default::default()
    }
}

#[test]
fn committee_fuses_isolated_experts_and_persists_final_response() -> Result<()> {
    let analyzer = EmotionalAnalyzer::new(EmotionalAnalyzerConfig::default(), Default::default());
    let memory = AlyssaMemoryManager::with_analyzer(":memory:", None, analyzer)?;
    let mut core =
        CoreIntegration::new(config("alyssa"), Personality::default(), Some(memory), None)?;
    let mut runtime = Runtime::default();
    for id in ["emotionalModel", "socialModel", "memoryModel"] {
        core.register_expert(Box::new(ExpertBase::new(config(id))), &mut runtime)?;
    }
    runtime.selected.clear();
    let input = "Estou feliz e quero lembrar do nosso passado, como podemos fazer isso?";
    assert_eq!(
        core.think_with_fusion(input, &mut runtime, "", "", "")?,
        "Oi!"
    );
    assert_eq!(runtime.backend.prompts.len(), runtime.selected.len());
    assert!(!runtime.backend.prompts.is_empty());
    assert!(
        runtime
            .backend
            .prompts
            .iter()
            .all(|prompt| !prompt.contains("[SINAL] happy"))
    );
    assert_eq!(runtime.backend.resets, 2 * runtime.backend.prompts.len());
    assert!(runtime.final_prompt.contains("[PENSAMENTOS]"));
    assert!(runtime.final_prompt.contains("[Emocional]"));
    assert_eq!(runtime.resets, 1);
    let memory = core.memory.as_ref().unwrap();
    assert_eq!(memory.get_relevant_memories("passado")?.len(), 1);
    Ok(())
}

#[test]
fn fast_path_skips_committee_and_fusion_falls_back() -> Result<()> {
    let mut core = CoreIntegration::new(config("alyssa"), Personality::default(), None, None)?;
    let mut runtime = Runtime::default();
    core.register_expert(
        Box::new(ExpertBase::new(config("socialModel"))),
        &mut runtime,
    )?;
    runtime.selected.clear();
    core.think_with_fusion("Oi!", &mut runtime, "", "", "")?;
    assert!(runtime.selected.is_empty());
    assert!(runtime.final_prompt.contains("[CONVERSA CASUAL]"));
    runtime.fail_final = true;
    let result = core.think_with_fusion(
        "Como posso resolver este problema complicado?",
        &mut runtime,
        "",
        "",
        "",
    )?;
    assert_eq!(result, "fallback");
    assert_eq!(runtime.resets, 2);
    Ok(())
}
