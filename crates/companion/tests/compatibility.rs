use companion::*;
use endocrine_emotion::HormoneProfile;
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../config")
        .join(name)
}

#[test]
fn personality_profile_and_hormones() {
    let profile = load_personality(fixture("personality.json"));
    assert!(profile.loaded);
    assert_eq!(profile.name, "Alyssa");
    assert_eq!(profile.trait_value("unknown", 0.3), 0.3);
    let hormones = HormoneProfile {
        cortisol: 0.9,
        serotonin: 0.2,
        ..Default::default()
    };
    let state = derive_current_state(&profile, Some(&hormones));
    assert!(state.contains("humor instável"));
    assert!(state.contains("paciência curta"));
    let rendered = generate_personality_context_at(&profile, Some(&hormones), 9);
    assert!(rendered.starts_with("[PERSONALIDADE]\nAlyssa: "));
    assert!(rendered.contains(&format!("Agora: {state}, manhã\n")));
    assert!(rendered.ends_with("[/PERSONALIDADE]\n"));
    assert!(generate_personality_context_at(&Personality::default(), None, 9).is_empty());
    assert!(generate_personality_context_at(&profile, None, 18).contains("Agora: noite\n"));
}

#[test]
fn persisted_preferences_preserve_legacy_schema_and_dates() {
    let path = std::env::temp_dir().join(format!("alyssa-rust-prefs-{}.json", std::process::id()));
    fs::write(
        &path,
        r#"{"preferences":[{"category":"música","value":"phonk","learned_at":"2025-01-01"}]}"#,
    )
    .unwrap();
    assert!(add_preference("som", "phonk", &path));
    assert!(add_preference("jogo", "Hollow Knight", &path));
    let prefs = load_preferences(&path);
    assert_eq!(prefs.len(), 2);
    assert_eq!(prefs[0].learned_at, "2025-01-01");
    assert_eq!(prefs[1].learned_at.len(), 10);
    assert_eq!(
        render_preferences_line(&path),
        "Gostos conhecidos do usuário: phonk (som), Hollow Knight (jogo)"
    );
    assert!(!add_preference("x", "", &path));
    fs::write(&path, "{ lixo").unwrap();
    assert!(load_preferences(&path).is_empty());
    fs::remove_file(path).unwrap();
}

#[test]
fn startup_cooldown_and_mood_priority() {
    let config = load_proactivity_config(fixture("proactivity.json"));
    let config = ProactivityConfig {
        boredom_threshold_s: 60,
        ..config
    };
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    let calm = HormoneProfile::default();
    let mut engine = ProactivityEngine::new(config, start);
    assert_eq!(engine.check(&calm, at(100)).trigger_type, TriggerType::None);
    assert_eq!(
        engine.check(&calm, at(120)).trigger_type,
        TriggerType::Boredom
    );
    engine.note_proactive_message(at(120));
    assert_eq!(engine.check(&calm, at(719)).trigger_type, TriggerType::None);
    let stressed = HormoneProfile {
        cortisol: 0.9,
        dopamine: 0.9,
        ..calm
    };
    assert_eq!(
        engine.check(&stressed, at(720)).trigger_type,
        TriggerType::StressCheck
    );
    engine.note_user_activity(at(710));
    assert_eq!(
        engine.check(&stressed, at(720)).trigger_type,
        TriggerType::None
    );
}

#[test]
fn presence_and_leisure_are_one_shot() {
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    let calm = HormoneProfile::default();
    let mut engine = ProactivityEngine::new(ProactivityConfig::default(), start);
    engine.note_presence(true, at(10));
    assert_eq!(
        engine.check(&calm, at(10)).trigger_type,
        TriggerType::FirstSighting
    );
    assert_eq!(engine.check(&calm, at(11)).trigger_type, TriggerType::None);
    engine.note_presence(false, at(20));
    assert_eq!(engine.check(&calm, at(259)).trigger_type, TriggerType::None);
    assert_eq!(
        engine.check(&calm, at(260)).trigger_type,
        TriggerType::AwayLeisure
    );
    assert_eq!(engine.check(&calm, at(261)).trigger_type, TriggerType::None);
    engine.note_presence(true, at(300));
    let welcome = engine.check(&calm, at(300));
    assert_eq!(welcome.trigger_type, TriggerType::UserReturned);
    assert!(welcome.reason.contains("se distraiu"));
    assert_ne!(
        engine.check(&calm, at(301)).trigger_type,
        TriggerType::UserReturned
    );
}
