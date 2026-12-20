use crate::{EmotionalAnalysis, EmotionalAnalyzer};
use embedder::Embedder;
use rusqlite::{Connection, OptionalExtension, Result, params};
use std::{
    collections::BTreeMap,
    f64::consts::TAU,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemoryId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IntentionId(pub i64);

impl MemoryId {
    pub fn is_valid(self) -> bool {
        self.0 > 0
    }
}
impl IntentionId {
    pub fn is_valid(self) -> bool {
        self.0 > 0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EmotionalState {
    pub name: String,
    pub intensity: f64,
    pub timestamp: i64,
}

impl Default for EmotionalState {
    fn default() -> Self {
        Self {
            name: "neutral".into(),
            intensity: 0.5,
            timestamp: timestamp(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Intention {
    pub id: IntentionId,
    pub description: String,
    pub intention_type: String,
    pub trigger: String,
    pub active: bool,
    pub motivation: f64,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MemoryLink {
    pub source_id: MemoryId,
    pub target_id: MemoryId,
    pub weight: f64,
    pub link_type: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContextualMemory {
    pub id: MemoryId,
    pub content: String,
    pub relevance_score: f64,
    pub emotion: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SemanticMemory {
    pub memory_id: MemoryId,
    pub content: String,
    pub similarity_score: f64,
    pub emotion: String,
    pub importance: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HybridMemoryResult {
    pub memory_id: MemoryId,
    pub content: String,
    pub text_score: f64,
    pub semantic_score: f64,
    pub combined_score: f64,
    pub emotion: String,
}

pub const DECAY_PER_HOUR: f64 = 0.01;
pub const MIN_IMPORTANCE: f64 = 0.3;
pub const HARD_LOCK_IMPORTANCE: f64 = 0.9;

fn timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

pub struct AdvancedMemorySystem<'a> {
    db: Connection,
    embedder: Option<&'a Embedder>,
    analyzer: EmotionalAnalyzer,
}

impl<'a> AdvancedMemorySystem<'a> {
    pub fn new(
        path: impl AsRef<Path>,
        embedder: Option<&'a Embedder>,
        analyzer: EmotionalAnalyzer,
    ) -> Result<Self> {
        let db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute_batch(include_str!("schema.sql"))?;
        Ok(Self {
            db,
            embedder,
            analyzer,
        })
    }

    pub fn has_embedder(&self) -> bool {
        self.embedder.is_some()
    }

    pub fn analyze_emotional_content(&self, text: &str) -> EmotionalAnalysis {
        self.analyzer.analyze_text(text)
    }

    pub fn analyze_conversation_emotions(&self, user: &str, assistant: &str) -> EmotionalAnalysis {
        self.analyzer.analyze_conversation(user, assistant)
    }

    pub fn get_auto_emotional_vector(&self, text: &str) -> Vec<f32> {
        self.analyze_emotional_content(text).emotional_vector
    }

    pub fn get_current_emotional_state(&self) -> Result<EmotionalState> {
        Ok(self.db.query_row("SELECT name, intensity, timestamp FROM emotional_states ORDER BY timestamp DESC, id DESC LIMIT 1", [], |row| {
            Ok(EmotionalState { name: row.get(0)?, intensity: row.get::<_, Option<f64>>(1)?.unwrap_or(0.5), timestamp: row.get::<_, Option<i64>>(2)?.unwrap_or_default() })
        }).optional()?.unwrap_or_default())
    }

    pub fn set_emotional_state(&mut self, emotion: &str, intensity: f64) -> Result<()> {
        let intensity = intensity.clamp(0.0, 1.0);
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO emotional_states (name, intensity, timestamp) VALUES (?1, ?2, ?3)",
            params![emotion, intensity, timestamp()],
        )?;
        if intensity > 0.7 {
            let intention = match emotion {
                "tristeza" => Some(("Refletir sobre sentimentos difíceis", "emocional")),
                "alegria" => Some(("Manter momentos positivos", "emocional")),
                "raiva" => Some(("Redirecionar frustrações", "emocional")),
                "medo" => Some(("Buscar segurança", "emocional")),
                "surpresa" => Some(("Explorar novidade", "emocional")),
                "confiança" => Some(("Apoiar outros", "emocional")),
                "antecipacao" => Some(("Planejar próximos passos", "planejamento")),
                _ => None,
            };
            if let Some((description, kind)) = intention {
                insert_intention(&tx, description, kind, &format!("emoção: {emotion}"), 0.3)?;
            }
        }
        tx.commit()
    }

    pub fn activate_intention(
        &self,
        description: &str,
        kind: &str,
        trigger: &str,
        motivation_boost: f64,
    ) -> Result<()> {
        insert_intention(&self.db, description, kind, trigger, motivation_boost)
    }

    pub fn deactivate_intention(&self, id: IntentionId) -> Result<()> {
        self.db
            .execute("UPDATE intentions SET active = 0 WHERE id = ?1", [id.0])?;
        Ok(())
    }

    pub fn get_active_intentions(&self) -> Result<Vec<Intention>> {
        let mut stmt = self.db.prepare("SELECT id, description, type, trigger, motivation, created_at FROM intentions WHERE active = 1 ORDER BY id")?;
        stmt.query_map([], |row| {
            Ok(Intention {
                id: IntentionId(row.get(0)?),
                description: row.get(1)?,
                intention_type: row.get(2)?,
                trigger: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                active: true,
                motivation: row.get::<_, Option<f64>>(4)?.unwrap_or(0.5),
                created_at: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
            })
        })?
        .collect()
    }

    pub fn store_memory_with_emotional_analysis(
        &mut self,
        content: &str,
        context: &str,
    ) -> Result<MemoryId> {
        let analysis = self.analyze_emotional_content(content);
        let importance = automatic_importance(content, &analysis);
        let now = timestamp();
        let angle = now.rem_euclid(86400) as f64 / 86400.0 * TAU;
        let vtime = format!("{:.6},{:.6}", angle.sin(), angle.cos());
        // Keep textual memory usable when embedding generation fails.
        let embedding =
            self.embedder
                .and_then(|embedder| match embedder.generate_embedding(content) {
                    Ok(embedding) => Some(embedding),
                    Err(error) => {
                        eprintln!("Error generating embedding: {error}");
                        None
                    }
                });
        let tx = self.db.transaction()?;
        tx.execute("INSERT INTO memories (conteudo, contexto, emocao, importancia, timestamp, vtime) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![content, context, analysis.dominant_emotion, importance, now, vtime])?;
        let id = MemoryId(tx.last_insert_rowid());
        if let Some(embedding) = embedding {
            store_embedding(&tx, id, &embedding)?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn store_embedding(&self, id: MemoryId, embedding: &[f32]) -> Result<()> {
        store_embedding(&self.db, id, embedding)
    }

    pub fn generate_and_store_embedding(&self, id: MemoryId, content: &str) -> Result<bool> {
        let Some(embedder) = self.embedder else {
            return Ok(false);
        };
        match embedder.generate_embedding(content) {
            Ok(embedding) => {
                self.store_embedding(id, &embedding)?;
                Ok(true)
            }
            Err(error) => {
                eprintln!("Error generating embedding: {error}");
                Ok(false)
            }
        }
    }

    pub fn search_contextual_memories(
        &self,
        query: &str,
        top_k: usize,
    ) -> Result<Vec<ContextualMemory>> {
        let state = self.get_current_emotional_state()?;
        let intentions = self.get_active_intentions()?;
        let mut stmt = self.db.prepare("SELECT id, conteudo, emocao, importancia FROM memories WHERE conteudo LIKE ?1 OR contexto LIKE ?1 ORDER BY importancia DESC LIMIT ?2")?;
        let pattern = format!("%{query}%");
        let rows = stmt.query_map(params![pattern, limit(top_k.saturating_mul(2))], |row| {
            let content: String = row.get(1)?;
            let emotion = row
                .get::<_, Option<String>>(2)?
                .unwrap_or_else(|| "neutral".into());
            let relevance_score = row.get::<_, Option<f64>>(3)?.unwrap_or(0.5)
                + relevance_boost(&content, &emotion, &state, &intentions);
            Ok(ContextualMemory {
                id: MemoryId(row.get(0)?),
                content,
                emotion,
                relevance_score,
            })
        })?;
        let mut results = rows.collect::<Result<Vec<_>>>()?;
        results.sort_by(|a, b| {
            b.relevance_score
                .total_cmp(&a.relevance_score)
                .then(a.id.cmp(&b.id))
        });
        results.truncate(top_k);
        Ok(results)
    }

    pub fn semantic_search(&self, query: &str, top_k: usize) -> Result<Vec<SemanticMemory>> {
        let Some(embedder) = self.embedder else {
            return Ok(Vec::new());
        };
        match embedder.generate_embedding(query) {
            Ok(embedding) => self.semantic_search_with_embedding(&embedding, top_k),
            Err(error) => {
                eprintln!("Error in semantic search: {error}");
                Ok(Vec::new())
            }
        }
    }

    pub fn semantic_search_with_embedding(
        &self,
        query: &[f32],
        top_k: usize,
    ) -> Result<Vec<SemanticMemory>> {
        let state = self.get_current_emotional_state()?;
        let intentions = self.get_active_intentions()?;
        let mut stmt = self.db.prepare("SELECT m.id, m.conteudo, m.emocao, m.importancia, me.embedding FROM memories m JOIN memory_embeddings me ON m.id = me.memory_id WHERE me.embedding IS NOT NULL")?;
        let mut rows = stmt.query([])?;
        let mut results = Vec::new();
        while let Some(row) = rows.next()? {
            let blob: Vec<u8> = row.get(4)?;
            if blob.len() != query.len().saturating_mul(4) || blob.is_empty() {
                continue;
            }
            let embedding: Vec<f32> = blob
                .chunks_exact(4)
                .map(|chunk| f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
                .collect();
            if embedding.iter().any(|v| !v.is_finite()) {
                continue;
            }
            let content: String = row.get(1)?;
            let emotion = row
                .get::<_, Option<String>>(2)?
                .unwrap_or_else(|| "neutral".into());
            let similarity_score = Embedder::cosine_similarity(query, &embedding)
                + relevance_boost(&content, &emotion, &state, &intentions);
            if similarity_score.is_finite() {
                results.push(SemanticMemory {
                    memory_id: MemoryId(row.get(0)?),
                    content,
                    emotion,
                    similarity_score,
                    importance: row.get::<_, Option<f64>>(3)?.unwrap_or(0.5),
                });
            }
        }
        results.sort_by(|a, b| {
            b.similarity_score
                .total_cmp(&a.similarity_score)
                .then(a.memory_id.cmp(&b.memory_id))
        });
        results.truncate(top_k);
        Ok(results)
    }

    pub fn hybrid_search(&self, query: &str, top_k: usize) -> Result<Vec<HybridMemoryResult>> {
        let candidates = top_k.saturating_mul(2);
        let mut combined = BTreeMap::new();
        for memory in self.search_contextual_memories(query, candidates)? {
            combined.insert(
                memory.id,
                HybridMemoryResult {
                    memory_id: memory.id,
                    content: memory.content,
                    emotion: memory.emotion,
                    text_score: memory.relevance_score,
                    semantic_score: 0.0,
                    combined_score: 0.0,
                },
            );
        }
        for memory in self.semantic_search(query, candidates)? {
            combined
                .entry(memory.memory_id)
                .and_modify(|item| item.semantic_score = memory.similarity_score)
                .or_insert(HybridMemoryResult {
                    memory_id: memory.memory_id,
                    content: memory.content,
                    emotion: memory.emotion,
                    text_score: 0.0,
                    semantic_score: memory.similarity_score,
                    combined_score: 0.0,
                });
        }
        let mut results: Vec<_> = combined.into_values().collect();
        for item in &mut results {
            item.combined_score = 0.4 * item.text_score + 0.6 * item.semantic_score;
        }
        results.sort_by(|a, b| {
            b.combined_score
                .total_cmp(&a.combined_score)
                .then(a.memory_id.cmp(&b.memory_id))
        });
        results.truncate(top_k);
        Ok(results)
    }

    pub fn create_memory_link(
        &self,
        source_id: MemoryId,
        target_id: MemoryId,
        weight: f64,
        kind: &str,
    ) -> Result<()> {
        self.db.execute(
            "INSERT INTO memory_links (source_id, target_id, weight, type) VALUES (?1, ?2, ?3, ?4)",
            params![source_id.0, target_id.0, weight, kind],
        )?;
        Ok(())
    }

    pub fn get_memory_links(&self, id: MemoryId) -> Result<Vec<MemoryLink>> {
        let mut stmt = self.db.prepare("SELECT source_id, target_id, weight, type FROM memory_links WHERE source_id = ?1 OR target_id = ?1")?;
        stmt.query_map([id.0], |row| {
            Ok(MemoryLink {
                source_id: MemoryId(row.get(0)?),
                target_id: MemoryId(row.get(1)?),
                weight: row.get::<_, Option<f64>>(2)?.unwrap_or(1.0),
                link_type: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
            })
        })?
        .collect()
    }

    pub fn link_memory_to_intention(&self, memory: MemoryId, intention: IntentionId) -> Result<()> {
        save_reflection(
            &self.db,
            memory,
            "intention_link",
            &format!("Linked explicitly to intention ID: {}", intention.0),
        )
    }

    pub fn apply_memory_decay(&self) -> Result<()> {
        self.db.execute("UPDATE memory_decay SET current_value = MAX(?1, current_value - ?2), last_access = ?3 WHERE current_value > ?1", params![MIN_IMPORTANCE, DECAY_PER_HOUR, timestamp()])?;
        Ok(())
    }

    pub fn generate_reflections(&mut self) -> Result<()> {
        let tx = self.db.transaction()?;
        let mut groups = BTreeMap::<String, (MemoryId, usize)>::new();
        {
            let mut stmt = tx.prepare("SELECT id, emocao FROM memories WHERE timestamp >= ?1 AND importancia >= 0.5 ORDER BY timestamp DESC, id DESC")?;
            let mut rows = stmt.query([timestamp() - 6 * 3600])?;
            while let Some(row) = rows.next()? {
                let id = MemoryId(row.get(0)?);
                let emotion = row
                    .get::<_, Option<String>>(1)?
                    .unwrap_or_else(|| "neutral".into());
                groups
                    .entry(emotion)
                    .and_modify(|(_, count)| *count += 1)
                    .or_insert((id, 1));
            }
        }
        for (emotion, (id, count)) in groups {
            if count >= 3 {
                save_reflection(
                    &tx,
                    id,
                    "emotional_pattern",
                    &format!(
                        "Notei que me senti muito {emotion} recentemente. Talvez isso signifique algo importante."
                    ),
                )?;
            }
        }
        tx.commit()
    }
}

fn limit(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn insert_intention(
    db: &Connection,
    description: &str,
    kind: &str,
    trigger: &str,
    boost: f64,
) -> Result<()> {
    db.execute("INSERT INTO intentions (description, type, trigger, active, motivation, created_at) SELECT ?1, ?2, ?3, 1, ?4, strftime('%Y-%m-%dT%H:%M:%S', 'now', 'localtime') WHERE NOT EXISTS (SELECT 1 FROM intentions WHERE description = ?1 AND active = 1)", params![description, kind, trigger, 0.5 + boost])?;
    Ok(())
}

fn store_embedding(db: &Connection, id: MemoryId, embedding: &[f32]) -> Result<()> {
    let bytes: Vec<u8> = embedding
        .iter()
        .flat_map(|value| value.to_ne_bytes())
        .collect();
    db.execute("INSERT OR REPLACE INTO memory_embeddings (memory_id, embedding, embedding_dimension, created_at) VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%S', 'now', 'localtime'))", params![id.0, bytes, limit(embedding.len())])?;
    Ok(())
}

fn save_reflection(db: &Connection, id: MemoryId, kind: &str, content: &str) -> Result<()> {
    db.execute("INSERT INTO reflections (memory_id, type, content, created_at) VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%S', 'now', 'localtime'))", params![id.0, kind, content])?;
    Ok(())
}

fn relevance_boost(
    content: &str,
    emotion: &str,
    state: &EmotionalState,
    intentions: &[Intention],
) -> f64 {
    let intention_boost = intentions
        .iter()
        .filter(|item| content.contains(&item.description))
        .map(|item| 0.3 * item.motivation)
        .sum::<f64>()
        .min(0.5);
    let emotional_boost = if emotion == state.name {
        0.2 * state.intensity
    } else {
        0.0
    };
    intention_boost + emotional_boost
}

pub fn automatic_importance(content: &str, analysis: &EmotionalAnalysis) -> f64 {
    let intensity = if analysis.emotional_vector.is_empty() {
        0.0
    } else {
        analysis
            .emotional_vector
            .iter()
            .map(|&score| f64::from(score))
            .sum::<f64>()
            / analysis.emotional_vector.len() as f64
    };
    let length_factor = (content.len() as f64 / 500.0).min(1.0);
    let strong_emotion = if matches!(analysis.dominant_emotion.as_str(), "raiva" | "alegria") {
        0.1
    } else {
        0.0
    };
    (0.5 + intensity * 0.3 + length_factor * 0.2 + strong_emotion).min(1.0)
}
