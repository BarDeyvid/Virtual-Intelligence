use std::fmt;

/// Represents the current hormonal state of the system.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HormoneProfile {
    /// Stress hormone (0.0 - 1.0)
    pub cortisol: f64,
    /// Reward/motivation hormone (0.0 - 1.0)
    pub dopamine: f64,
    /// Social bonding hormone (0.0 - 1.0)
    pub oxytocin: f64,
    /// Mood/stability hormone (0.0 - 1.0)
    pub serotonin: f64,
    /// Energy/alertness hormone (0.0 - 1.0)
    pub adrenaline: f64,
}

impl Default for HormoneProfile {
    fn default() -> Self {
        Self {
            cortisol: EndocrineSystem::BASELINE_CORTISOL,
            dopamine: EndocrineSystem::BASELINE_DOPAMINE,
            oxytocin: EndocrineSystem::BASELINE_OXYTOCIN,
            serotonin: EndocrineSystem::BASELINE_SEROTONIN,
            adrenaline: EndocrineSystem::BASELINE_ADRENALINE,
        }
    }
}

impl HormoneProfile {
    /// Get the overall emotional state based on hormone levels.
    pub fn get_emotional_state(&self) -> &'static str {
        if self.cortisol > 0.6 && self.adrenaline > 0.5 {
            "anxious"
        } else if self.cortisol > 0.5 && self.serotonin < 0.3 {
            "stressed"
        } else if self.dopamine > 0.7 && self.serotonin > 0.6 {
            "euphoric"
        } else if self.dopamine > 0.6 {
            "motivated"
        } else if self.oxytocin > 0.6 {
            "social"
        } else if self.serotonin > 0.6 && self.cortisol < 0.3 {
            "calm"
        } else if self.adrenaline > 0.6 {
            "alert"
        } else {
            "neutral"
        }
    }

    fn clamp_all(&mut self) {
        let min = EndocrineSystem::MIN_HORMONE;
        let max = EndocrineSystem::MAX_HORMONE;

        self.cortisol = self.cortisol.clamp(min, max);
        self.dopamine = self.dopamine.clamp(min, max);
        self.oxytocin = self.oxytocin.clamp(min, max);
        self.serotonin = self.serotonin.clamp(min, max);
        self.adrenaline = self.adrenaline.clamp(min, max);
    }
}

impl fmt::Display for HormoneProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[HORMONAL STATE]\n\
             \x20 Cortisol: {} (stress)\n\
             \x20 Dopamine: {} (reward)\n\
             \x20 Oxytocin: {} (social)\n\
             \x20 Serotonin: {} (mood)\n\
             \x20 Adrenaline: {} (alert)\n\
             \x20 Current State: {}",
            self.cortisol,
            self.dopamine,
            self.oxytocin,
            self.serotonin,
            self.adrenaline,
            self.get_emotional_state()
        )
    }
}

/// Manages hormonal levels and their influence on AI behavior.
#[derive(Debug, Clone)]
pub struct EndocrineSystem {
    current_levels: HormoneProfile,
    baseline_levels: HormoneProfile,
}

impl Default for EndocrineSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl EndocrineSystem {
    pub const MAX_HORMONE: f64 = 1.0;
    pub const MIN_HORMONE: f64 = 0.0;
    pub const BASELINE_CORTISOL: f64 = 0.2;
    pub const BASELINE_DOPAMINE: f64 = 0.5;
    pub const BASELINE_OXYTOCIN: f64 = 0.3;
    pub const BASELINE_SEROTONIN: f64 = 0.4;
    pub const BASELINE_ADRENALINE: f64 = 0.1;
    pub const DEFAULT_DECAY_RATE: f64 = 0.05;

    pub fn new() -> Self {
        let baseline_levels = HormoneProfile::default();
        Self {
            current_levels: baseline_levels,
            baseline_levels,
        }
    }

    pub fn get_hormone_profile(&self) -> &HormoneProfile {
        &self.current_levels
    }

    pub fn get_hormone_level(&self, hormone_name: &str) -> f64 {
        match hormone_name {
            "cortisol" => self.current_levels.cortisol,
            "dopamine" => self.current_levels.dopamine,
            "oxytocin" => self.current_levels.oxytocin,
            "serotonin" => self.current_levels.serotonin,
            "adrenaline" => self.current_levels.adrenaline,
            _ => 0.0,
        }
    }

    pub fn set_hormone_level(&mut self, hormone_name: &str, level: f64) {
        let level = level.clamp(Self::MIN_HORMONE, Self::MAX_HORMONE);

        match hormone_name {
            "cortisol" => self.current_levels.cortisol = level,
            "dopamine" => self.current_levels.dopamine = level,
            "oxytocin" => self.current_levels.oxytocin = level,
            "serotonin" => self.current_levels.serotonin = level,
            "adrenaline" => self.current_levels.adrenaline = level,
            _ => {}
        }
    }

    /// Update hormone levels based on expert contributions.
    pub fn update_hormone_levels<S: AsRef<str>>(&mut self, expert_signals: &[S]) {
        for signal in expert_signals {
            let lower = signal.as_ref().to_lowercase();

            // Stress/anxiety triggers
            if ["stress", "anxiety", "worried", "concerning"]
                .iter()
                .any(|kw| lower.contains(kw))
            {
                self.current_levels.cortisol += 0.15;
                self.current_levels.adrenaline += 0.10;
            }

            // Reward/achievement triggers
            if ["reward", "success", "excellent", "amazing"]
                .iter()
                .any(|kw| lower.contains(kw))
            {
                self.current_levels.dopamine += 0.15;
                self.current_levels.serotonin += 0.10;
            }

            // Social/connection triggers
            if ["social", "connection", "friend", "kind", "love"]
                .iter()
                .any(|kw| lower.contains(kw))
            {
                self.current_levels.oxytocin += 0.15;
                self.current_levels.serotonin += 0.10;
            }

            // Dark/negative triggers
            if ["dark", "cruel", "destructive"]
                .iter()
                .any(|kw| lower.contains(kw))
            {
                self.current_levels.cortisol += 0.10;
                self.current_levels.adrenaline += 0.10;
            }
        }

        self.current_levels.clamp_all();
    }

    /// Apply gradual hormone metabolism/decay toward baseline.
    /// Pass `None` to use `DEFAULT_DECAY_RATE` (0.05).
    pub fn apply_metabolism(&mut self, decay_rate: Option<f64>) {
        let rate = decay_rate.unwrap_or(Self::DEFAULT_DECAY_RATE).clamp(0.0, 1.0);

        self.current_levels.cortisol +=
            (self.baseline_levels.cortisol - self.current_levels.cortisol) * rate;
        self.current_levels.dopamine +=
            (self.baseline_levels.dopamine - self.current_levels.dopamine) * rate;
        self.current_levels.oxytocin +=
            (self.baseline_levels.oxytocin - self.current_levels.oxytocin) * rate;
        self.current_levels.serotonin +=
            (self.baseline_levels.serotonin - self.current_levels.serotonin) * rate;
        self.current_levels.adrenaline +=
            (self.baseline_levels.adrenaline - self.current_levels.adrenaline) * rate;

        self.current_levels.clamp_all();
    }

    pub fn reset_to_baseline(&mut self) {
        self.current_levels = self.baseline_levels;
    }

    /// Get multiplier for an expert based on hormonal state (range: [0.5, 2.0]).
    pub fn get_expert_weight_multiplier(&self, expert_id: &str) -> f64 {
        let c = self.current_levels;

        let multiplier = match expert_id {
            "darkModel" | "rebellModel" => 0.8 + (c.cortisol * 1.2),
            "socialModel" => 0.8 + (c.oxytocin * 1.2),
            "creativeModel" => 0.8 + (c.dopamine * 0.8),
            "analyticalModel" => 0.6 + ((1.0 - c.cortisol) * 0.8),
            "memoryModel" => 0.7 + (c.serotonin * 0.6),
            "introspectiveModel" => 0.8 + ((c.serotonin + (1.0 - c.cortisol)) * 0.4),
            "emotionalModel" => 0.8 + (c.dopamine.max(c.cortisol) * 0.8),
            _ => 1.0 + (c.dopamine - c.cortisol) * 0.3,
        };

        multiplier.clamp(0.5, 2.0)
    }

    /// Generate hormonal context string for injection into prompts.
    pub fn generate_hormonal_system_context(&self) -> String {
        let stress = if self.is_stressed() { "HIGH" } else { "normal" };
        let mood = if self.current_levels.dopamine > 0.6 {
            "optimistic"
        } else {
            "cautious"
        };
        let social = if self.is_socially_engaged() {
            ", Social: ENGAGED"
        } else {
            ""
        };

        format!(
            "[SYSTEM: ENDOCRINE STATE] You are currently feeling {}. Stress level: {}, Mood: {}{}. Cortisol: {} | Dopamine: {} | Oxytocin: {}.",
            self.current_levels.get_emotional_state(),
            stress,
            mood,
            social,
            self.current_levels.cortisol,
            self.current_levels.dopamine,
            self.current_levels.oxytocin
        )
    }

    pub fn trigger_stress_response(&mut self, intensity: f64) {
        let intensity = intensity.clamp(0.0, 1.0);
        self.current_levels.cortisol += intensity * 0.6;
        self.current_levels.adrenaline += intensity * 0.6;
        self.current_levels.serotonin -= intensity * 0.3;
        self.current_levels.clamp_all();
    }

    pub fn trigger_reward_response(&mut self, intensity: f64) {
        let intensity = intensity.clamp(0.0, 1.0);
        self.current_levels.dopamine += intensity * 0.4;
        self.current_levels.serotonin += intensity * 0.3;
        self.current_levels.cortisol -= intensity * 0.2;
        self.current_levels.clamp_all();
    }

    pub fn trigger_social_response(&mut self, intensity: f64) {
        let intensity = intensity.clamp(0.0, 1.0);
        self.current_levels.oxytocin += intensity * 0.5;
        self.current_levels.serotonin += intensity * 0.3;
        self.current_levels.clamp_all();
    }

    pub fn is_stressed(&self) -> bool {
        self.current_levels.cortisol > 0.6
    }

    pub fn is_rewarded(&self) -> bool {
        self.current_levels.dopamine > 0.7
    }

    pub fn is_socially_engaged(&self) -> bool {
        self.current_levels.oxytocin > 0.6
    }
}