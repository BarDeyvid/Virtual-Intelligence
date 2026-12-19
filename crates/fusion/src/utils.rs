use std::collections::{BTreeMap, BTreeSet, HashSet};
use crate::ExpertContribution;

/// Returns a Jaccard similarity score in [0, 1] between two strings.
#[inline]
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

    if uni > 0 {
        inter as f32 / uni as f32
    } else {
        0.0
    }
}

#[inline]
pub fn calculate_committee_coeherence(contributions: Vec<ExpertContribution>) -> f32 {
    if contributions.len() <= 1 {
        return 1.0;
    }

    let compatible = |a: &str, b: &str| {
        !(a.contains("[ERRO]") && b.contains("[ERRO]"))
    };

    let mut agree: usize = 0;
    let mut total: usize = 0;

    for (i, a) in contributions.iter().enumerate() {
        for b in &contributions[i + 1..] {
            if compatible(&a.response, &b.response) {
                agree += 1;
            }
            total += 1;
        }
    }
    if total > 0 {
        agree as f32 / total as f32
    } else {
        0.0
    }
}

#[inline]
pub fn apply_topk_gating(
    weights: &mut BTreeMap<String, f64>,
    top_k: Option<usize>,
    threshold: Option<f64>
) -> BTreeSet<String> {
    let top_k = top_k.unwrap_or(3);
    let threshold = threshold.unwrap_or(0.15);

    let entries: Vec<(&String, &mut f64)> = weights.iter_mut().collect();

    let mut active = BTreeSet::new();
    for(i, (key, val)) in entries.into_iter().enumerate() {
        if i < top_k && *val >= threshold {
            active.insert(key.clone());
        } else {
            *val += 0.0;
        }
    }

    active
}