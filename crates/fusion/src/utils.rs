use std::collections::{BTreeMap, BTreeSet, HashSet};
use crate::ExpertContribution;

/// Returns a Jaccard similarity score in [0, 1] between two strings.
pub fn calculate_string_similarity(s1: &str, s2: &str) -> f32 {
    if s1.is_empty() && s2.is_empty() {
        return 1.0;
    }
    if s1.is_empty() || s2.is_empty() {
        return 0.0;
    }

    fn tokenize(text: &str) -> HashSet<&str> {
        text.split(|c: char| !c.is_alphanumeric() && c != '\'')
            .filter(|tok| !tok.is_empty())
            .collect()
    }

    let s1_lower = s1.to_lowercase();
    let s2_lower = s2.to_lowercase();

    let w1 = tokenize(&s1_lower);
    let w2 = tokenize(&s2_lower);

    if w1.is_empty() && w2.is_empty() {
        return 1.0;
    }
    if w1.is_empty() || w2.is_empty() {
        return 0.0;
    }

    let inter = w1.intersection(&w2).count();
    let uni = w1.len() + w2.len() - inter;

    inter as f32 / uni as f32
}

pub fn calculate_committee_coherence(
    contributions: &[ExpertContribution],
) -> f32 {
    let n = contributions.len() as f64;

    if n <= 1.0 {
        return 1.0;
    }

    let e = contributions
        .iter()
        .filter(|c| c.response.contains("[ERRO]"))
        .count() as f64;

    (1.0 - (e * (e - 1.0)) / (n * (n - 1.0))) as f32
}

pub fn apply_topk_gating(
    weights: &mut BTreeMap<String, f64>,
    top_k: Option<usize>,
    threshold: Option<f64>,
) -> BTreeSet<String> {
    let top_k = top_k.unwrap_or(3);
    let threshold = threshold.unwrap_or(0.15);

    let mut entries: Vec<_> = weights.iter_mut().collect();

    entries.sort_by(|a, b| b.1.total_cmp(a.1));

    let mut active = BTreeSet::new();

    for (i, (key, val)) in entries.into_iter().enumerate() {
        if i < top_k && *val >= threshold {
            active.insert(key.clone());
        } else {
            *val = 0.0;
        }
    }

    active
}