use companion::{Personality, generate_personality_context};
use endocrine_emotion::EndocrineSystem;
use fusion::{ExpertContribution, WeightedFusion};
use memory::HybridMemoryResult;
use std::collections::BTreeMap;

pub fn is_small_talk(input: &str) -> bool {
    let lower = input.to_lowercase();
    let has_question_mark = lower.contains('?');
    let stripped: String = lower
        .chars()
        .filter(|c| !c.is_ascii_punctuation())
        .collect();
    let greetings = [
        "oi",
        "olá",
        "e aí",
        "eai",
        "tudo bem",
        "como vai",
        "bom dia",
        "boa tarde",
        "boa noite",
        "oi tudo bem",
        "olá como você está",
        "hey",
        "hello",
        "hi",
    ];
    if greetings.iter().any(|greeting| {
        stripped.contains(greeting) && (stripped.len() <= 15 || stripped == *greeting)
    }) {
        return true;
    }
    let indicators = [
        "porque", "como", "quando", "onde", "por que", "explica", "ajuda", "preciso", "problema",
        "questão",
    ];
    !has_question_mark
        && !indicators.iter().any(|word| stripped.contains(word))
        && stripped.len() < 30
}

pub fn detect_emotion_with_heuristics(input: &str) -> String {
    if is_small_talk(input) {
        return "neutralidade".into();
    }
    let detected = WeightedFusion::detect_emotion(input);
    if detected == "surpresa" && input.len() < 50 {
        let lower = input.to_lowercase();
        let indicators = [
            "incrível",
            "incrivel",
            "uau",
            "nossa",
            "caramba",
            "surpresa",
            "inesperado",
            "não acredito",
            "sério",
        ];
        if !indicators.iter().any(|word| lower.contains(word)) {
            return "curiosidade".into();
        }
    }
    detected
}

pub fn augment_input(input: &str, memories: &[HybridMemoryResult]) -> String {
    let filtered: Vec<_> = memories
        .iter()
        .filter(|memory| {
            (memory.content.contains('?') || memory.content.len() > 20)
                && !memory.emotion.contains("erro")
        })
        .take(3)
        .collect();
    if filtered.is_empty() {
        return input.into();
    }
    let mut context = String::from("\n[CONTEXTO DE MEMÓRIA ANTERIOR - ISOLADO PARA ESTE TURNO]\n");
    for memory in filtered {
        let content = &memory.content;
        if content.len() > 150 {
            context.push_str(&format!(
                "- {}...\n",
                &content[..content.floor_char_boundary(150)]
            ));
        } else {
            context.push_str(&format!("- {content}\n"));
        }
    }
    context.push_str("[FIM CONTEXTO ISOLADO]\n");
    context.push_str(input);
    context
}

fn thought_label(id: &str) -> String {
    for (needle, label) in [
        ("emotional", "Emocional"),
        ("introspect", "Introspectivo"),
        ("social", "Social"),
        ("analyt", "Analítico"),
        ("creat", "Criativo"),
        ("memory", "Memória"),
    ] {
        if id.contains(needle) {
            return label.into();
        }
    }
    let mut chars = id.chars();
    chars.next().map_or_else(String::new, |first| {
        format!("{}{}", first.to_uppercase(), chars.as_str())
    })
}

pub fn render_thoughts(
    contributions: &[ExpertContribution],
    emotion: &str,
    memories: &[HybridMemoryResult],
) -> String {
    let mut thoughts = String::from("[PENSAMENTOS]\n");
    if !emotion.is_empty() {
        thoughts.push_str(&format!("[Emoção]: {emotion}\n"));
    }
    let mut sorted: Vec<_> = contributions
        .iter()
        .filter(|c| c.expert_id != "alyssa")
        .collect();
    sorted.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    let mut grouped = BTreeMap::<String, Vec<&str>>::new();
    for contribution in sorted {
        grouped
            .entry(thought_label(&contribution.expert_id))
            .or_default()
            .push(&contribution.response);
    }
    for (label, responses) in grouped {
        thoughts.push_str(&format!("[{label}]: {}\n", responses.join(" ")));
    }
    if !memories.is_empty() {
        thoughts.push_str("[Memória de Longo Prazo]:\n");
        for memory in memories {
            thoughts.push_str(&format!(
                "- {} (Emoção: {})\n",
                memory.content, memory.emotion
            ));
        }
    }
    thoughts.push_str("[/PENSAMENTOS]\n\n");
    thoughts
}

pub struct PromptContext<'a> {
    pub personality: &'a Personality,
    pub endocrine: &'a EndocrineSystem,
    pub ambient: &'a str,
    pub tools: &'a str,
}

impl PromptContext<'_> {
    pub fn personality_block(&self) -> String {
        generate_personality_context(self.personality, Some(self.endocrine.get_hormone_profile()))
    }

    pub fn fused(
        &self,
        input: &str,
        contributions: &[ExpertContribution],
        emotion: &str,
        memories: &[HybridMemoryResult],
    ) -> String {
        let mut prompt = self.personality_block();
        if !prompt.is_empty() {
            prompt.push('\n');
        }
        prompt.push_str(&self.endocrine.generate_hormonal_system_context());
        prompt.push('\n');
        prompt.push_str(self.ambient);
        prompt.push_str(&render_thoughts(contributions, emotion, memories));
        if !self.tools.is_empty() {
            prompt.push_str(self.tools);
            prompt.push('\n');
        }
        prompt.push_str(&format!("ENTRADA DO USUÁRIO: \"{input}\"\n\nBaseado nos pensamentos acima e seu estado hormonal atual, forneça sua resposta como Alyssa:"));
        prompt
    }
}

pub fn strip_response_tags(response: String) -> String {
    if let Some((_, body)) = response.split_once("[RESPOSTA]") {
        if let Some((body, _)) = body.split_once("[/RESPOSTA]") {
            return body.trim().into();
        }
    }
    response
}
