use crate::local_time::local_time;
use endocrine_emotion::HormoneProfile;
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path};

pub const PERSONALITY_FILE: &str = "config/personality.json";

#[derive(Debug, Clone, PartialEq)]
pub struct Personality {
    pub name: String,
    pub identity: String,
    pub traits: BTreeMap<String, f64>,
    pub interests: Vec<String>,
    pub style_rules: Vec<String>,
    pub emoji_frequency: f64,
    pub loaded: bool,
}

impl Default for Personality {
    fn default() -> Self {
        Self {
            name: "Alyssa".into(),
            identity: String::new(),
            traits: BTreeMap::new(),
            interests: Vec::new(),
            style_rules: Vec::new(),
            emoji_frequency: 0.0,
            loaded: false,
        }
    }
}

impl Personality {
    pub fn trait_value(&self, key: &str, fallback: f64) -> f64 {
        self.traits.get(key).copied().unwrap_or(fallback)
    }

    fn from_json(json: &Value) -> Option<Self> {
        let mut profile = Self::default();
        if let Some(name) = json.get("name") {
            profile.name = name.as_str()?.into();
        }
        if let Some(identity) = json.get("identity") {
            profile.identity = identity.as_str()?.into();
        }
        if let Some(traits) = json["traits"].as_object() {
            profile.traits = traits
                .iter()
                .filter_map(|(key, value)| Some((key.clone(), value.as_f64()?)))
                .collect();
        }
        profile.interests = strings(&json["interests"]);
        profile.style_rules = strings(&json["speech"]["style_rules"]);
        profile.emoji_frequency = json["speech"]["emoji_frequency"].as_f64().unwrap_or(0.0);
        profile.loaded = true;
        Some(profile)
    }
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

pub fn load_personality(path: impl AsRef<Path>) -> Personality {
    let path = path.as_ref();
    let result = fs::read_to_string(path)
        .ok()
        .and_then(|data| serde_json::from_str(&data).ok())
        .and_then(|json| Personality::from_json(&json));
    if result.is_none() {
        eprintln!("[Personality] Perfil indisponível: {}", path.display());
    }
    result.unwrap_or_default()
}

pub fn period_of_day(hour: i32) -> &'static str {
    match hour {
        0..=5 => "madrugada",
        6..=11 => "manhã",
        12..=17 => "tarde",
        _ => "noite",
    }
}

pub fn current_local_hour() -> i32 {
    local_time().map_or(0, |time| time.tm_hour)
}

pub fn derive_current_state(p: &Personality, hormones: Option<&HormoneProfile>) -> String {
    let Some(h) = hormones else {
        return String::new();
    };
    let energy = 0.5 * h.dopamine + 0.5 * h.adrenaline;
    let mood = h.serotonin - 0.5 * h.cortisol;
    let patience = p.trait_value("patience", 0.5) - 0.5 * h.cortisol + 0.2 * h.oxytocin;
    let sass = p.trait_value("sass", 0.5) + 0.2 * h.adrenaline - 0.1 * h.oxytocin;

    let mut state = vec![
        if energy < 0.25 {
            "energia baixa"
        } else if energy > 0.6 {
            "energia alta"
        } else {
            "energia normal"
        },
        if mood < 0.15 {
            "humor instável, meio no limite"
        } else if mood > 0.45 {
            "de bom humor"
        } else {
            "humor estável"
        },
    ];
    if patience < 0.25 {
        state.push("paciência curta hoje");
    } else if patience > 0.6 {
        state.push("paciente");
    }
    if h.oxytocin > 0.6 {
        state.push("mais carinhosa que o normal");
    }
    if sass > 0.7 {
        state.push("respondona");
    }
    state.join(", ")
}

pub fn generate_personality_context(p: &Personality, h: Option<&HormoneProfile>) -> String {
    generate_personality_context_at(p, h, current_local_hour())
}

pub fn generate_personality_context_at(
    p: &Personality,
    h: Option<&HormoneProfile>,
    hour: i32,
) -> String {
    if !p.loaded {
        return String::new();
    }
    let mut block = format!("[PERSONALIDADE]\n{}: {}\n", p.name, p.identity);
    if !p.interests.is_empty() {
        block.push_str(&format!("Curte: {}\n", p.interests.join(", ")));
    }
    if !p.style_rules.is_empty() {
        block.push_str(&format!("Estilo: {}\n", p.style_rules.join("; ")));
    }
    let state = derive_current_state(p, h);
    let period = period_of_day(hour);
    if state.is_empty() {
        block.push_str(&format!("Agora: {period}\n"));
    } else {
        block.push_str(&format!("Agora: {state}, {period}\n"));
    }
    block.push_str("[/PERSONALIDADE]\n");
    block
}
