use anyhow::{Result, bail};
use experts::*;
use std::path::PathBuf;

#[derive(Default)]
struct TestBackend {
    prompt: String,
    resets: usize,
    fail: bool,
    initialized: bool,
}

impl ExpertBackend for TestBackend {
    fn initialize_lora(&mut self, _: &SimpleModelConfig) -> Result<()> {
        self.initialized = true;
        Ok(())
    }
    fn chat_template(&self) -> Option<&str> {
        Some("<|turn>")
    }
    fn format_chat(&self, _: &[ChatMessage]) -> Result<String> {
        bail!("unexpected template path")
    }
    fn clear_kv_cache(&mut self) {
        self.resets += 1;
    }
    fn generate_raw(
        &mut self,
        prompt: &str,
        _: &SimpleModelParameters,
        stream: Option<&mut dyn FnMut(&str)>,
    ) -> Result<String> {
        self.prompt = prompt.into();
        if self.fail {
            bail!("generation failed");
        }
        let response = "[SINAL] alegria [CONFIANÇA] 0.9 [CONTEXTO] animado";
        if let Some(stream) = stream {
            stream(response);
        }
        Ok(response.into())
    }
}

#[test]
fn config_matches_real_file() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../config/ConfigsLLM.json");
    let configs = load_config(path).unwrap();
    let emotional = configs
        .iter()
        .find(|cfg| cfg.id == "emotionalModel")
        .unwrap();
    assert_eq!(emotional.params.temperature, 0.7);
    assert_eq!(emotional.params.max_tokens, 64);
    assert_eq!(emotional.n_ctx, 4096);
}

#[test]
fn isolated_context_and_cleanup() {
    let expert = ExpertBase::new(SimpleModelConfig {
        id: "emotionalModel".into(),
        system_prompt: "Especialista".into(),
        role_instruction: "Analise emoção".into(),
        use_lora: true,
        lora_path: "adapter.gguf".into(),
        ..Default::default()
    });
    let history: Vec<_> = (0..6)
        .map(|index| ChatMessage::new("assistant", format!("message-{index}")))
        .collect();
    let mut backend = TestBackend::default();
    expert.initialize(&mut backend).unwrap();
    assert!(backend.initialized);
    let mut streamed = String::new();
    let result = expert.get_contribution(
        "Oi",
        &mut backend,
        None,
        &history,
        "metrics",
        Some(&mut |token| streamed.push_str(token)),
    );
    assert_eq!(result.expert_id, "emotionalModel");
    assert_eq!(result.response, streamed);
    assert!(backend.prompt.contains("<|turn>model\nmessage-2"));
    assert!(!backend.prompt.contains("message-1"));
    assert!(backend.prompt.contains("[ROLE]: Analise emoção\nOi"));
    assert_eq!(backend.resets, 2);
    assert_eq!(history.len(), 6);
    assert!(expert.history().is_empty());
    backend.fail = true;
    let fallback = expert.get_contribution("Oi", &mut backend, None, &history, "", None);
    assert_eq!(fallback.response, "[VAZIO] Sem resposta do especialista");
    assert_eq!(backend.resets, 4);
}

#[test]
fn parser_preserves_gameplay_fallback_and_utf8() {
    assert!(parse_expert_signal("[SINAL] qualquer", "gameplayModel").starts_with("[AÇÃO] esperar"));
    assert_eq!(
        parse_expert_signal("início [REFLEXÃO] ideia", "introspectiveModel"),
        "[REFLEXÃO] ideia"
    );
    let result = parse_expert_signal(&format!("{}ã", "a".repeat(199)), "creativeModel");
    assert_eq!(result, format!("{}...", "a".repeat(199)));
}
