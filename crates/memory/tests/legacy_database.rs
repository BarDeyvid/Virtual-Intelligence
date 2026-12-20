use memory::*;
use rusqlite::{Connection, params};

fn analyzer() -> EmotionalAnalyzer {
    EmotionalAnalyzer::new(
        EmotionalAnalyzerConfig::default(),
        [("alegria".into(), vec!["feliz".into()])]
            .into_iter()
            .collect(),
    )
}

#[test]
fn reads_existing_cpp_schema_and_embeddings() -> rusqlite::Result<()> {
    let path = std::env::temp_dir().join(format!("alyssa-memory-port-{}.db", std::process::id()));
    {
        let db = Connection::open(&path)?;
        db.execute_batch(include_str!("../src/schema.sql"))?;
        db.execute("INSERT INTO memories (id, conteudo, emocao, importancia) VALUES (42, 'memória antiga', 'neutral', 0.8)", [])?;
        let legacy_blob: Vec<u8> = [1.0_f32, 0.0]
            .into_iter()
            .flat_map(f32::to_ne_bytes)
            .collect();
        db.execute("INSERT INTO memory_embeddings (memory_id, embedding, embedding_dimension) VALUES (42, ?1, 2)", params![legacy_blob])?;
    }
    {
        let mut memory = AdvancedMemorySystem::new(&path, None, analyzer())?;
        assert_eq!(
            memory.search_contextual_memories("antiga", 5)?[0].id,
            MemoryId(42)
        );
        assert_eq!(
            memory.semantic_search_with_embedding(&[1.0, 0.0], 5)?[0].memory_id,
            MemoryId(42)
        );
        let id = memory.store_memory_with_emotional_analysis("muito feliz!", "conversation")?;
        assert!(id.0 > 42);
        memory.store_embedding(id, &[0.0, 1.0])?;
        assert_eq!(
            memory.semantic_search_with_embedding(&[0.0, 1.0], 1)?[0].memory_id,
            id
        );
        memory.create_memory_link(id, MemoryId(42), 0.8, "association")?;
        assert_eq!(memory.get_memory_links(MemoryId(42))?[0].source_id, id);
        memory.set_emotional_state("alegria", 0.9)?;
        memory.set_emotional_state("alegria", 0.9)?;
        assert_eq!(memory.get_active_intentions()?.len(), 1);
    }
    {
        let memory = AdvancedMemorySystem::new(&path, None, analyzer())?;
        assert_eq!(memory.get_current_emotional_state()?.name, "alegria");
        assert_eq!(memory.get_active_intentions()?.len(), 1);
    }
    std::fs::remove_file(path).unwrap();
    Ok(())
}

#[test]
fn manager_stores_interaction_and_detects_intention() -> rusqlite::Result<()> {
    let mut manager = AlyssaMemoryManager::with_analyzer(":memory:", None, analyzer())?;
    let id = manager.process_interaction("Quero aprender, estou muito feliz!", "Legal!")?;
    assert!(id.is_valid());
    assert_eq!(manager.get_relevant_memories("aprender")?[0].id, id);
    assert!(
        manager
            .get_active_intentions()?
            .iter()
            .any(|item| item.description == "Aprender novo tópico")
    );
    assert_eq!(manager.get_hybrid_memories("aprender")?[0].memory_id, id);
    assert_eq!(manager.get_semantic_memories("aprender")?.len(), 0);
    Ok(())
}

#[test]
fn analyzer_preserves_vector_order_and_weights() {
    let analyzer = analyzer();
    let excited = analyzer.analyze_text("muito feliz!");
    assert_eq!(excited.dominant_emotion, "alegria");
    assert_eq!(excited.emotional_vector.len(), 8);
    assert_eq!(excited.emotional_vector[0], 1.0);
    assert_eq!(
        analyzer.analyze_text("não feliz").dominant_emotion,
        "neutral"
    );
}
