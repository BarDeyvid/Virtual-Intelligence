use crate::{
    AdvancedMemorySystem, ContextualMemory, EmotionalAnalyzer, EmotionalState, HybridMemoryResult,
    Intention, IntentionId, MemoryId, SemanticMemory,
};
use embedder::Embedder;
use rusqlite::Result;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct MemorySearchConfig {
    pub default_top_k: usize,
    pub text_weight: f64,
    pub semantic_weight: f64,
    pub intention_boost_weight: f64,
    pub emotional_boost_weight: f64,
    pub min_similarity_score: f64,
}

impl Default for MemorySearchConfig {
    fn default() -> Self {
        Self {
            default_top_k: 5,
            text_weight: 0.4,
            semantic_weight: 0.6,
            intention_boost_weight: 0.3,
            emotional_boost_weight: 0.2,
            min_similarity_score: 0.1,
        }
    }
}

pub struct AlyssaMemoryManager<'a> {
    memory_system: AdvancedMemorySystem<'a>,
    search_config: MemorySearchConfig,
    interaction_count: usize,
    legacy_interaction_count: usize,
}

impl<'a> AlyssaMemoryManager<'a> {
    pub fn new(path: impl AsRef<Path>, embedder: Option<&'a Embedder>) -> Result<Self> {
        Self::with_analyzer(path, embedder, EmotionalAnalyzer::default())
    }

    pub fn with_analyzer(
        path: impl AsRef<Path>,
        embedder: Option<&'a Embedder>,
        analyzer: EmotionalAnalyzer,
    ) -> Result<Self> {
        Ok(Self {
            memory_system: AdvancedMemorySystem::new(path, embedder, analyzer)?,
            search_config: MemorySearchConfig {
                default_top_k: 3,
                ..Default::default()
            },
            interaction_count: 0,
            legacy_interaction_count: 0,
        })
    }

    pub fn set_search_config(&mut self, config: MemorySearchConfig) {
        self.search_config = config;
    }
    pub fn search_config(&self) -> &MemorySearchConfig {
        &self.search_config
    }

    pub fn process_interaction(&mut self, user: &str, assistant: &str) -> Result<MemoryId> {
        let analysis = self
            .memory_system
            .analyze_conversation_emotions(user, assistant);
        self.memory_system
            .set_emotional_state(&analysis.dominant_emotion, analysis.confidence)?;
        let id = self.memory_system.store_memory_with_emotional_analysis(
            &format!("{user} | {assistant}"),
            "conversation",
        )?;
        self.analyze_input_for_intentions(user)?;
        self.interaction_count += 1;
        if self.interaction_count.is_multiple_of(10) {
            self.maintain_memory()?;
        }
        Ok(id)
    }

    pub fn process_interaction_with_vector(
        &mut self,
        user: &str,
        assistant: &str,
        emotional_vector: &[f32],
    ) -> Result<Option<MemoryId>> {
        if emotional_vector.is_empty() || emotional_vector.iter().sum::<f32>() <= 0.1 {
            return self.process_interaction(user, assistant).map(Some);
        }
        let mut emotion = "neutral";
        let mut intensity = 0.0_f32;
        for (candidate, &score) in ["alegria", "tristeza", "raiva", "medo", "surpresa"]
            .into_iter()
            .zip(emotional_vector)
        {
            if score > intensity {
                emotion = candidate;
                intensity = score;
            }
        }
        self.memory_system
            .set_emotional_state(emotion, f64::from(intensity))?;
        self.analyze_input_for_intentions(user)?;
        self.legacy_interaction_count += 1;
        if self.legacy_interaction_count.is_multiple_of(10) {
            self.maintain_memory()?;
        }
        Ok(None)
    }

    fn maintain_memory(&mut self) -> Result<()> {
        self.memory_system.apply_memory_decay()?;
        self.memory_system.generate_reflections()
    }

    fn analyze_input_for_intentions(&self, user: &str) -> Result<()> {
        let input = user.to_lowercase();
        for (keyword, description, kind) in [
            ("aprender", "Aprender novo tópico", "aprendizado"),
            ("como funciona", "Entender mecanismos", "curiosidade"),
            ("problema", "Resolver desafio", "resolução"),
            ("lembrar", "Recuperar informação", "memória"),
        ] {
            if input.contains(keyword) {
                return self
                    .memory_system
                    .activate_intention(description, kind, keyword, 0.2);
            }
        }
        Ok(())
    }

    pub fn get_relevant_memories(&self, context: &str) -> Result<Vec<ContextualMemory>> {
        self.memory_system
            .search_contextual_memories(context, self.search_config.default_top_k)
    }
    pub fn get_semantic_memories(&self, context: &str) -> Result<Vec<SemanticMemory>> {
        self.memory_system
            .semantic_search(context, self.search_config.default_top_k)
    }
    pub fn get_hybrid_memories(&self, context: &str) -> Result<Vec<HybridMemoryResult>> {
        self.memory_system
            .hybrid_search(context, self.search_config.default_top_k)
    }
    pub fn get_current_emotional_state(&self) -> Result<EmotionalState> {
        self.memory_system.get_current_emotional_state()
    }
    pub fn get_active_intentions(&self) -> Result<Vec<Intention>> {
        self.memory_system.get_active_intentions()
    }
    pub fn store_memory_with_emotional_analysis(
        &mut self,
        content: &str,
        context: &str,
    ) -> Result<MemoryId> {
        self.memory_system
            .store_memory_with_emotional_analysis(content, context)
    }
    pub fn link_memory_to_intention(&self, memory: MemoryId, intention: IntentionId) -> Result<()> {
        self.memory_system
            .link_memory_to_intention(memory, intention)
    }
    pub fn set_current_goal(&self, goal: &str, kind: &str) -> Result<()> {
        self.memory_system
            .activate_intention(goal, kind, "user_defined", 0.5)
    }
    pub fn process_identity_fact(&self, value: &str, kind: &str) -> Result<()> {
        self.memory_system.activate_intention(
            &format!("Identificar {kind} como {value}"),
            "identity",
            &format!("fact: {kind}"),
            0.5,
        )
    }
}
