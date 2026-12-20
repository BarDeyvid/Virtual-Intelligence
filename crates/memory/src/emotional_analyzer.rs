use endocrine_emotion::{EmotionLexicon, EmotionLexiconLoader};
use regex::Regex;
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct EmotionalAnalyzerConfig {
    pub emotion_categories: Vec<String>,
    pub default_weights: BTreeMap<String, f64>,
    pub lexicon_word_weight: f64,
    pub intensifier_boost: f64,
    pub negation_penalty: f64,
    pub exclamation_boost: f64,
    pub question_boost: f64,
    pub period_frustration_boost: f64,
    pub min_confidence_threshold: f64,
    pub user_input_weight: f64,
    pub ai_response_weight: f64,
}

impl Default for EmotionalAnalyzerConfig {
    fn default() -> Self {
        let categories = [
            "alegria",
            "tristeza",
            "raiva",
            "medo",
            "surpresa",
            "confiança",
            "antecipacao",
            "desgosto",
        ];
        Self {
            emotion_categories: categories.iter().map(|name| (*name).into()).collect(),
            default_weights: categories
                .into_iter()
                .zip([1.0, 1.0, 1.0, 1.0, 0.8, 0.9, 0.7, 0.9])
                .map(|(name, weight)| (name.into(), weight))
                .collect(),
            lexicon_word_weight: 0.1,
            intensifier_boost: 0.15,
            negation_penalty: 0.1,
            exclamation_boost: 0.05,
            question_boost: 0.08,
            period_frustration_boost: 0.05,
            min_confidence_threshold: 0.1,
            user_input_weight: 0.7,
            ai_response_weight: 0.3,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EmotionalAnalysis {
    pub emotional_vector: Vec<f32>,
    pub dominant_emotion: String,
    pub confidence: f64,
    pub emotion_scores: BTreeMap<String, f64>,
}

pub struct EmotionalAnalyzer {
    config: EmotionalAnalyzerConfig,
    lexicon: EmotionLexicon,
    patterns: Vec<(String, Regex)>,
}

impl Default for EmotionalAnalyzer {
    fn default() -> Self {
        Self::new(
            EmotionalAnalyzerConfig::default(),
            EmotionLexiconLoader::load_default_portuguese_lexicon(),
        )
    }
}

impl EmotionalAnalyzer {
    pub fn new(config: EmotionalAnalyzerConfig, lexicon: EmotionLexicon) -> Self {
        let lexicon: EmotionLexicon = lexicon
            .into_iter()
            .map(|(emotion, words)| {
                (
                    emotion,
                    words.into_iter().map(|word| word.to_lowercase()).collect(),
                )
            })
            .collect();
        let patterns = lexicon
            .iter()
            .flat_map(|(emotion, words)| {
                words.iter().filter_map(move |word| {
                    if word.is_empty() {
                        return None;
                    }
                    Regex::new(&format!(r"\b{}\b", regex::escape(word)))
                        .ok()
                        .map(|pattern| (emotion.clone(), pattern))
                })
            })
            .collect();
        Self {
            config,
            lexicon,
            patterns,
        }
    }

    pub fn analyze_text(&self, text: &str) -> EmotionalAnalysis {
        let text = text.to_lowercase();
        let mut scores: BTreeMap<String, f64> = self
            .config
            .emotion_categories
            .iter()
            .map(|name| (name.clone(), 0.0))
            .collect();
        for (emotion, pattern) in &self.patterns {
            let count = pattern.find_iter(&text).count();
            if count > 0 {
                let weight = self
                    .config
                    .default_weights
                    .get(emotion)
                    .copied()
                    .unwrap_or(1.0);
                *scores.entry(emotion.clone()).or_default() +=
                    count as f64 * self.config.lexicon_word_weight * weight;
            }
        }
        for (words, delta) in [
            (
                "muito|extremamente|totalmente|completamente|realmente|verdadeiramente|absolutamente",
                self.config.intensifier_boost,
            ),
            ("não|nem|nunca|jamais", -self.config.negation_penalty),
        ] {
            let pattern = Regex::new(&format!(r"\b(?:{words})\s+(\w+)")).expect("valid pattern");
            for capture in pattern.captures_iter(&text) {
                for (emotion, lexicon_words) in &self.lexicon {
                    if lexicon_words.iter().any(|word| word == &capture[1]) {
                        *scores.entry(emotion.clone()).or_default() += delta;
                    }
                }
            }
        }
        let exclamations = text.matches('!').count() as f64;
        for score in scores.values_mut() {
            *score += exclamations * self.config.exclamation_boost;
        }
        let questions = text.matches('?').count() as f64;
        if questions > 0.0 {
            *scores.entry("surpresa".into()).or_default() += questions * self.config.question_boost;
            *scores.entry("antecipacao".into()).or_default() +=
                questions * self.config.question_boost / 2.0;
        }
        if text.matches('.').count() >= 3 && text.len() < 40 {
            for emotion in ["raiva", "desgosto"] {
                *scores.entry(emotion.into()).or_default() += self.config.period_frustration_boost;
            }
        }
        self.summarize(scores)
    }

    pub fn analyze_conversation(&self, user: &str, assistant: &str) -> EmotionalAnalysis {
        let user = self.analyze_text(user);
        let assistant = self.analyze_text(assistant);
        let scores = self
            .config
            .emotion_categories
            .iter()
            .map(|emotion| {
                let score = user
                    .emotion_scores
                    .get(emotion)
                    .copied()
                    .unwrap_or_default()
                    * self.config.user_input_weight
                    + assistant
                        .emotion_scores
                        .get(emotion)
                        .copied()
                        .unwrap_or_default()
                        * self.config.ai_response_weight;
                (emotion.clone(), score)
            })
            .collect();
        self.summarize(scores)
    }

    fn summarize(&self, scores: BTreeMap<String, f64>) -> EmotionalAnalysis {
        let max_score = self
            .config
            .emotion_categories
            .iter()
            .map(|emotion| scores.get(emotion).copied().unwrap_or_default())
            .fold(0.0_f64, f64::max);
        let emotional_vector = self
            .config
            .emotion_categories
            .iter()
            .map(|emotion| {
                if max_score > 0.0 {
                    (scores.get(emotion).copied().unwrap_or_default() / max_score) as f32
                } else {
                    0.0
                }
            })
            .collect();
        let mut dominant = "neutral";
        let mut best = self.config.min_confidence_threshold;
        for (emotion, &score) in &scores {
            if score > best {
                best = score;
                dominant = emotion;
            }
        }
        EmotionalAnalysis {
            emotional_vector,
            dominant_emotion: dominant.into(),
            confidence: (scores.values().sum::<f64>() / 2.0).clamp(0.0, 1.0),
            emotion_scores: scores,
        }
    }
}
