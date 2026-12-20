use alyssa_net::{
    CoreIntegration, IntegrationRuntime, LlamaRuntime, OpenRouterConfig, OpenRouterRuntime,
};
use anyhow::{Context, Result};
use companion::Personality;
use embedder::Embedder;
use experts::{EXPERT_CONFIG_FILE, ExpertBase, load_config};
use llama_cpp_2::llama_backend::LlamaBackend;
use memory::AlyssaMemoryManager;
use std::{
    fs,
    io::{self, BufRead, Write},
    path::Path,
};

fn conversation(
    core: &mut CoreIntegration<'_>,
    runtime: &mut dyn IntegrationRuntime,
) -> Result<()> {
    let input = io::stdin();
    let mut lines = input.lock().lines();
    println!("Alyssa (Rust) — digite /sair para encerrar.");
    loop {
        print!("Você> ");
        io::stdout().flush()?;
        let Some(line) = lines.next() else {
            break;
        };
        let line = line?;
        if line.trim() == "/sair" {
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        match core.think_with_fusion(&line, runtime, "", "", "") {
            Ok(response) => println!("Alyssa> {response}"),
            Err(error) => eprintln!("Erro: {error:#}"),
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    if std::env::args().any(|arg| arg == "--help" || arg == "-h") {
        println!(
            "cargo run -p alyssa_net\nUsa config/ConfigsLLM.json para selecionar o backend local ou OpenRouter. Execute na raiz do projeto."
        );
        return Ok(());
    }
    let configs = load_config(EXPERT_CONFIG_FILE)?;
    let final_config = configs
        .iter()
        .find(|config| config.id == "alyssa")
        .context("Modelo alyssa ausente de ConfigsLLM.json")?
        .clone();
    if let Some(remote_config) = OpenRouterConfig::from_file(EXPERT_CONFIG_FILE)? {
        let mut runtime = OpenRouterRuntime::new(remote_config, ".env")?;
        let mut core = CoreIntegration::new(final_config, Personality::default(), None, None)?;
        core.remote_direct = true;
        core.watch_personality(companion::PERSONALITY_FILE);
        return conversation(&mut core, &mut runtime);
    }

    let embedding_config = embedder::Config::load_or_create("config/embedder_config.json")?;
    let embedder = if Path::new(&embedding_config.model_path).is_file() {
        Some(Embedder::new("config/embedder_config.json")?)
    } else {
        None
    };
    let owned_backend = if embedder.is_none() {
        Some(LlamaBackend::init()?)
    } else {
        None
    };
    let backend = embedder
        .as_ref()
        .map(Embedder::backend)
        .or(owned_backend.as_ref())
        .context("Backend llama.cpp indisponível")?;
    let grammar = fs::read_to_string("config/grammars/router.gbnf").unwrap_or_default();
    let mut runtime = LlamaRuntime::new(backend, &configs, u32::MAX, grammar)?;
    let memory = AlyssaMemoryManager::new("alyssa_advanced_memory.db", embedder.as_ref())?;
    let mut core = CoreIntegration::new(
        final_config,
        Personality::default(),
        Some(memory),
        embedder.as_ref(),
    )?;
    core.watch_personality(companion::PERSONALITY_FILE);
    let root: serde_json::Value = serde_json::from_str(&fs::read_to_string(EXPERT_CONFIG_FILE)?)?;
    core.router_adaptive = root["router_mode"].as_str() == Some("adaptive");
    for config in configs
        .into_iter()
        .filter(|config| config.id != "alyssa" && config.id != "gameplayModel")
    {
        core.register_expert(Box::new(ExpertBase::new(config)), &mut runtime)?;
    }
    conversation(&mut core, &mut runtime)
}
