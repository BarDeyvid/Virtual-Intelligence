// Equivalente exato ao std::map (ordenado). Para O(1), use HashMap.
use aho_corasick::AhoCorasick;
use deunicode::deunicode;
use std::collections::BTreeMap;
use std::sync::LazyLock;
use embedder::Embedder;

/// Representa a contribuição de um expert com sua resposta e metadados.
#[derive(Debug, Clone)]
pub struct ExpertContribution {
    pub expert_id: String,
    pub weight: f64,
    pub response: String,
    pub embedding: Vec<f32>,
    pub source: String,
}

/// Realiza a fusão ponderada de respostas de experts.
/// O `'a` (lifetime) garante que a referência `embedder` viva pelo menos tanto quanto a struct.
pub struct WeightedFusion<'a> {
    // Campos SEM `pub` são privados (equivalente ao bloco `private: `)
    embedder: &'a Embedder,

    // Em Rust, valores padrão NÃO são definidos aqui, mas sim no construtor `new()`
    emotion_weight_base: f64,
    context_similarity_weight: f64,
    historical_relevance_weight: f64,

    // Cache de similaridades
    expert_affinities: BTreeMap<String, f64>,
}

// Bloco `impl`: equivalente aos métodos da classe em C++
impl<'a> WeightedFusion<'a> {
    /// Equivalente ao construtor em C++ (por convenção, chama-se `new`).
    pub fn new(embedder: &'a Embedder) -> Self {
        Self {
            embedder,
            emotion_weight_base: 0.3,
            context_similarity_weight: 0.4,
            historical_relevance_weight: 0.3,
            expert_affinities: BTreeMap::new(),
        }
    }

    /// Calcula pesos baseados em regras.
    /// `&self` equivale a um método `const` em C++ (não modifica a struct).
    /// Se precisar alterar `self.expert_affinities`, troque para `&mut self`.
    pub fn calculate_rule_based_weights(
        &self,
        input: &str,
        available_experts: &[String],
    ) -> BTreeMap<String, f64> {
        Self::rule_based_weights(input, available_experts)
    }

    pub fn rule_based_weights(
        input: &str,
        available_experts: &[String],
    ) -> BTreeMap<String, f64> {
        let normalized_input = deunicode(input);
        let mut weights: BTreeMap<String, f64> = available_experts
            .iter()
            .map(|expert| (expert.clone(), 0.1))
            .collect();

        static MATCHER: LazyLock<AhoCorasick> = LazyLock::new(|| {
            AhoCorasick::builder()
                .ascii_case_insensitive(true)
                .build([
                    // Emotional: 0..6
                    "feliz",
                    "triste",
                    "raiva",
                    "medo",
                    "amo",
                    "odeio",
                    // Memory: 6..10
                    "lembr",
                    "memoria",
                    "passado",
                    "antes",
                    // Introspective: 10..14
                    "porque",
                    "como funciona",
                    "pensar",
                    "analisar",
                    // Social: 14..18
                    "oi",
                    "ola",
                    "bom dia",
                    "tchau",
                ])
                .unwrap()
        });

        let mut matched = [false; 4];

        for mat in MATCHER.find_overlapping_iter(&normalized_input) {
            match mat.pattern().as_usize() {
                0..=5 => matched[0] = true,
                6..=9 => matched[1] = true,
                10..=13 => matched[2] = true,
                14..=17 => matched[3] = true,
                _ => unreachable!(),
            }
        }

        const RULES: [(&str, f64); 4] = [
            ("emotionalModel", 0.6),
            ("memoryModel", 0.5),
            ("introspectiveModel", 0.5),
            ("socialModel", 0.4),
        ];

        for (i, &(expert, bonus)) in RULES.iter().enumerate() {
            if matched[i] {
                if let Some(weight) = weights.get_mut(expert) {
                    *weight += bonus;
                }
            }
        }

        let mut sum = 0.0;

        for weight in weights.values_mut() {
            *weight = weight.exp();
            sum += *weight;
        }

        for weight in weights.values_mut() {
            *weight /= sum;
        }

        weights
    }

    /// Calcula a similaridade de cosseno entre dois embeddings.
    pub fn calculate_semantic_similarity(&self, emb1: &[f32], emb2: &[f32]) -> f64 {
        if emb1.len() != emb2.len() || emb1.is_empty() {
            return 0.0;
        };

        let (mut dot_product, mut norm1, mut norm2) = (0.0_f64, 0.0_f64, 0.0_f64);

        for (&a, &b) in emb1.iter().zip(emb2.iter()) {
            let (a, b) = (a as f64, b as f64);
            dot_product += a * b;
            norm1 += a * a;
            norm2 += b * b;
        }

        let denom = norm1.sqrt() * norm2.sqrt();
        if denom == 0.0 {
            0.0
        } else {
            dot_product / denom
        }
    }

    /// Detecta a emoção a partir do input do usuário.
    pub fn detect_emotion_from_input(&self, input: &str) -> String {
        Self::detect_emotion(input)
    }

    pub fn detect_emotion(input: &str) -> String {
        let lower_input = input.to_lowercase();

        const EMOTION_KEYWORDS: &[(&str, &[&str])] = &[
            ("happy", &["feliz", "alegre", "amo", "adorei", "legal"]),
            ("sad", &["triste", "infeliz", "deprimido", "choro", "sofro"]),
            (
                "analytical",
                &["porque", "como", "explique", "analise", "entenda"],
            ),
        ];

        let mut scores: BTreeMap<&str, usize> = BTreeMap::new();

        for &(emotion, keywords) in EMOTION_KEYWORDS {
            for &keyword in keywords {
                if lower_input.contains(keyword) {
                    *scores.entry(emotion).or_insert(0) += 1;
                }
            }
        }

        scores
            .into_iter()
            .max_by_key(|&(_, count)| count)
            .map(|(emotion, _)| emotion.to_string())
            .unwrap_or_else(|| "neutral".to_string())
    }

    pub fn extract_keywords(&self, text: &str) -> String {
        text.to_owned()
    }
}
