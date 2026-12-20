use endocrine_emotion::HormoneProfile;
use serde::Deserialize;
use std::{fs, path::Path, time::Instant};

pub const PROACTIVITY_CONFIG_FILE: &str = "config/proactivity.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TriggerType {
    #[default]
    None,
    Boredom,
    StressCheck,
    Excitement,
    UserReturned,
    AwayLeisure,
    FirstSighting,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProactiveTrigger {
    pub trigger_type: TriggerType,
    pub reason: String,
}

impl ProactiveTrigger {
    fn new(trigger_type: TriggerType, reason: impl Into<String>) -> Self {
        Self {
            trigger_type,
            reason: reason.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct ProactivityConfig {
    pub enabled: bool,
    pub check_interval_s: i32,
    pub boredom_threshold_s: i32,
    pub min_idle_for_mood_s: i32,
    pub cooldown_s: i32,
    pub startup_grace_s: i32,
    pub presence_detection: bool,
    pub presence_check_interval_s: i32,
    pub min_away_for_welcome_s: i32,
    pub away_leisure: bool,
    pub leisure_after_away_s: i32,
    pub max_cortisol_for_boredom: f64,
    pub stress_cortisol_threshold: f64,
    pub excitement_dopamine_threshold: f64,
}

impl Default for ProactivityConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            check_interval_s: 60,
            boredom_threshold_s: 300,
            min_idle_for_mood_s: 120,
            cooldown_s: 600,
            startup_grace_s: 120,
            presence_detection: true,
            presence_check_interval_s: 90,
            min_away_for_welcome_s: 180,
            away_leisure: true,
            leisure_after_away_s: 240,
            max_cortisol_for_boredom: 0.7,
            stress_cortisol_threshold: 0.65,
            excitement_dopamine_threshold: 0.75,
        }
    }
}

pub fn load_proactivity_config(path: impl AsRef<Path>) -> ProactivityConfig {
    fs::read_to_string(path)
        .ok()
        .and_then(|data| serde_json::from_str(&data).ok())
        .unwrap_or_default()
}

/// Only the fields consumed by the decision engine, independent of OpenCV.
#[derive(Debug, Clone, Default)]
pub struct VisionObservation {
    pub valid: bool,
    pub face_detected: bool,
    pub user_identity: String,
    pub active_window_class: String,
    pub active_window_title: String,
    pub gesture: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisionTrigger {
    pub trigger_type: &'static str,
    pub reason: &'static str,
}

pub struct ProactivityEngine {
    config: ProactivityConfig,
    start: Instant,
    last_activity: Instant,
    last_proactive: Option<Instant>,
    presence: Option<bool>,
    away_since: Instant,
    welcome_pending: Option<i64>,
    first_sighting_pending: bool,
    leisure_done_this_absence: bool,
    last_vision_trigger: Option<Instant>,
    user_was_present: bool,
    pending_vision_trigger: Option<VisionTrigger>,
}

fn elapsed_seconds(now: Instant, then: Instant) -> i64 {
    if now >= then {
        now.duration_since(then).as_secs() as i64
    } else {
        -(then.duration_since(now).as_secs() as i64)
    }
}

impl ProactivityEngine {
    pub fn new(config: ProactivityConfig, start: Instant) -> Self {
        Self {
            config,
            start,
            last_activity: start,
            last_proactive: None,
            presence: None,
            away_since: start,
            welcome_pending: None,
            first_sighting_pending: false,
            leisure_done_this_absence: false,
            last_vision_trigger: None,
            user_was_present: false,
            pending_vision_trigger: None,
        }
    }

    pub fn config(&self) -> &ProactivityConfig {
        &self.config
    }

    pub fn note_user_activity(&mut self, now: Instant) {
        self.last_activity = now;
    }

    pub fn note_proactive_message(&mut self, now: Instant) {
        self.last_proactive = Some(now);
    }

    pub fn user_present(&self) -> bool {
        self.presence.unwrap_or(true)
    }

    pub fn idle_seconds(&self, now: Instant) -> i64 {
        elapsed_seconds(now, self.last_activity)
    }

    pub fn seconds_since_proactive(&self, now: Instant) -> i64 {
        if let Some(last) = self.last_proactive {
            elapsed_seconds(now, last)
        } else {
            let backdate =
                (i64::from(self.config.cooldown_s) - i64::from(self.config.startup_grace_s)).max(0);
            elapsed_seconds(now, self.start) + backdate
        }
    }

    pub fn note_presence(&mut self, present: bool, now: Instant) {
        match (self.presence, present) {
            (Some(false), true) => {
                let away = elapsed_seconds(now, self.away_since);
                if away >= i64::from(self.config.min_away_for_welcome_s) {
                    self.welcome_pending = Some(away);
                }
            }
            (None | Some(true), false) => {
                self.away_since = now;
                self.leisure_done_this_absence = false;
            }
            (None, true) => self.first_sighting_pending = true,
            _ => {}
        }
        self.presence = Some(present);
    }

    pub fn check(&mut self, h: &HormoneProfile, now: Instant) -> ProactiveTrigger {
        if !self.config.enabled {
            return ProactiveTrigger::default();
        }
        if std::mem::take(&mut self.first_sighting_pending) {
            return ProactiveTrigger::new(
                TriggerType::FirstSighting,
                "Você acabou de ligar e a webcam já viu o usuário na frente do PC. Cumprimente ele(a) de um jeito casual e curto, como quem chega e já encontra a pessoa ali.",
            );
        }
        if let Some(away) = self.welcome_pending.take() {
            let mut reason = format!(
                "Você viu pela webcam que o usuário acabou de voltar pro computador depois de ~{} minuto(s) fora. Dê boas-vindas de volta de um jeito casual e curto, sem exagerar.",
                away / 60
            );
            if self.leisure_done_this_absence {
                reason.push_str(" Enquanto ele estava fora você se distraiu na internet — pode mencionar de leve o que estava fazendo.");
            }
            return ProactiveTrigger::new(TriggerType::UserReturned, reason);
        }
        if !self.user_present() {
            let away = elapsed_seconds(now, self.away_since);
            if self.config.away_leisure
                && !self.leisure_done_this_absence
                && away >= i64::from(self.config.leisure_after_away_s)
            {
                self.leisure_done_this_absence = true;
                return ProactiveTrigger::new(
                    TriggerType::AwayLeisure,
                    format!(
                        "O usuário saiu do computador faz {} minuto(s) e você está sozinha. Que tal explorar algo interessante na internet ou abrir um site que você gosta? Seja breve e casual, como quem se distrai sozinha por alguns instantes.",
                        away / 60
                    ),
                );
            }
            return ProactiveTrigger::default();
        }
        if self.seconds_since_proactive(now) < i64::from(self.config.cooldown_s) {
            return ProactiveTrigger::default();
        }
        let idle = self.idle_seconds(now);
        if idle >= i64::from(self.config.boredom_threshold_s)
            && h.cortisol <= self.config.max_cortisol_for_boredom
        {
            return ProactiveTrigger::new(
                TriggerType::Boredom,
                format!(
                    "O usuário está quieto há {} minuto(s) e você está entediada. Puxe assunto de forma natural: comente algo de um dos seus interesses, faça uma pergunta ou uma observação casual sobre o momento.",
                    idle / 60
                ),
            );
        }
        if idle < i64::from(self.config.min_idle_for_mood_s) {
            return ProactiveTrigger::default();
        }
        if h.cortisol >= self.config.stress_cortisol_threshold {
            return ProactiveTrigger::new(
                TriggerType::StressCheck,
                "Seu nível de estresse está alto e o clima da conversa ficou pesado. Pergunte de forma leve e genuína se está tudo bem com o usuário.",
            );
        }
        if h.dopamine >= self.config.excitement_dopamine_threshold {
            return ProactiveTrigger::new(
                TriggerType::Excitement,
                "Você está animada e cheia de energia. Sugira algo interessante pra fazer agora ou compartilhe uma ideia aleatória que te empolgou.",
            );
        }
        ProactiveTrigger::default()
    }

    pub fn process_vision(&mut self, snap: &VisionObservation, now: Instant) {
        if !self.config.enabled || !snap.valid {
            return;
        }
        let cooldown = i64::from(self.config.cooldown_s);
        if snap.face_detected && snap.user_identity == "Deyvid" && !self.user_was_present {
            if self.vision_cooldown_elapsed(now, cooldown) {
                self.pending_vision_trigger = Some(VisionTrigger {
                    trigger_type: "welcome_back",
                    reason: "Welcome back, Deyvid! Nice to see you.",
                });
                self.last_vision_trigger = Some(now);
            }
            self.user_was_present = true;
        } else if !snap.face_detected {
            self.user_was_present = false;
        }
        if (snap.active_window_class.contains("minecraft")
            || snap.active_window_title.contains("Minecraft"))
            && self.vision_cooldown_elapsed(now, cooldown * 2)
        {
            self.pending_vision_trigger = Some(VisionTrigger {
                trigger_type: "game_help",
                reason: "Need a strategy for that boss? I'm watching.",
            });
            self.last_vision_trigger = Some(now);
        }
        if snap.gesture == "wave" {
            println!("[Proactivity] Wave gesture detected.");
        }
    }

    fn vision_cooldown_elapsed(&self, now: Instant, threshold: i64) -> bool {
        self.last_vision_trigger
            .is_none_or(|last| elapsed_seconds(now, last) > threshold)
    }

    pub fn take_vision_trigger(&mut self) -> Option<VisionTrigger> {
        self.pending_vision_trigger.take()
    }
}
