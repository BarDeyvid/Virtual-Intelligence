use std::collections::HashMap;
use std::fs;
use std::path::Path;
use serde_json::Value;

pub type EmotionLexicon = HashMap<String, Vec<String>>;

/// Handles loading and saving of emotion lexicons from/to JSON files.
pub struct EmotionLexiconLoader;

impl EmotionLexiconLoader {
    /// Default path to the Portuguese lexicon JSON file.
    pub const DEFAULT_LEXICON_PATH: &'static str = "config/LexiconPortuguese.json";

    /// Loads the default Portuguese lexicon from the default file path.
    /// Returns an empty map if loading fails.
    pub fn load_default_portuguese_lexicon() -> EmotionLexicon {
        println!(
            "Tentando carregar o lexicon padrao do caminho: {}",
            Self::DEFAULT_LEXICON_PATH
        );

        let emotion_lexicons = Self::load_lexicon_from_file(Self::DEFAULT_LEXICON_PATH);

        if emotion_lexicons.is_empty() {
            eprintln!("AVISO: Falha ao carregar o lexicon padrao do arquivo. O mapa esta vazio.");
        }

        emotion_lexicons
    }

    /// Loads an emotion lexicon from a specified JSON file.
    /// Returns an empty map if the file cannot be opened or parsed.
    pub fn load_lexicon_from_file<P: AsRef<Path>>(filepath: P) -> EmotionLexicon {
        let path = filepath.as_ref();
        let mut lexicon = EmotionLexicon::new();

        let content = match fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) => {
                eprintln!(
                    "Erro: Nao foi possivel abrir o arquivo JSON em {:?}: {}",
                    path, e
                );
                return lexicon;
            }
        };

        let parsed: Value = match serde_json::from_str(&content) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("Erro de parsing JSON em {:?}: {}", path, e);
                return lexicon;
            }
        };

        if let Some(obj) = parsed.as_object() {
            for (emotion, value) in obj {
                if let Some(arr) = value.as_array() {
                    let words: Vec<String> = arr
                        .iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect();
                    lexicon.insert(emotion.clone(), words);
                } else {
                    eprintln!(
                        "Aviso: O valor para a emocao '{}' nao e um array no JSON.",
                        emotion
                    );
                }
            }
        } else {
            eprintln!("Erro: O JSON raiz em {:?} nao e um objeto.", path);
        }

        lexicon
    }

    /// Saves an emotion lexicon to a JSON file with 2-space indentation.
    pub fn save_lexicon_to_file<P: AsRef<Path>>(lexicon: &EmotionLexicon, filepath: P) {
        let path = filepath.as_ref();

        let json_str = match serde_json::to_string_pretty(lexicon) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Erro ao serializar o lexicon para JSON: {}", e);
                return;
            }
        };

        if let Err(e) = fs::write(path, json_str) {
            eprintln!(
                "Erro: Nao foi possivel salvar o arquivo JSON em {:?}: {}",
                path, e
            );
        }
    }
}