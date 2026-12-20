use anyhow::{Context, Result};
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaModel};
use serde::{Deserialize, Serialize};
use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub model_path: String,
    pub embedding_dimension: i32,
    pub seed: i32,
    pub n_ctx: u32,
    pub n_batch: u32,
    pub n_threads: i32,
    pub n_gpu_layers: u32,
    pub use_mlock: bool,
    pub use_mmap: bool,
    pub f16_kv: bool,
    /// 0 = none, 1 = L2, 2 = scaled
    pub embd_normalize: i32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            model_path: "models/ggml-model.gguf".to_string(),
            embedding_dimension: 4096,
            seed: -1,
            n_ctx: 8192,
            n_batch: 8192,
            n_threads: 0,
            n_gpu_layers: 0,
            use_mlock: false,
            use_mmap: true,
            f16_kv: true,
            embd_normalize: 2,
        }
    }
}

impl Config {
    pub fn load_or_create(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();

        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                fs::create_dir_all(parent)?;
            }
        }

        if path.exists() {
            let content = fs::read_to_string(path)
                .with_context(|| format!("Falha ao ler config em {:?}", path))?;
            let config: Config = serde_json::from_str(&content)
                .with_context(|| format!("JSON inválido em {:?}", path))?;
            Ok(config)
        } else {
            let mut config = Config::default();
            if Path::new("models/ggml-model-q4_0.gguf").exists() {
                config.model_path = "models/ggml-model-q4_0.gguf".to_string();
            }
            config.save(path)?;
            Ok(config)
        }
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)?;
        Ok(())
    }
}

pub struct Embedder {
    config: Config,
    #[allow(dead_code)]
    config_path: PathBuf,
    backend: LlamaBackend,
    model: LlamaModel,
    n_embd: usize,
}

impl Embedder {
    pub fn backend(&self) -> &LlamaBackend {
        &self.backend
    }

    pub fn new(config_path: impl AsRef<Path>) -> Result<Self> {
        let config_path = config_path.as_ref().to_path_buf();
        let mut config = Config::load_or_create(&config_path)?;

        let backend = LlamaBackend::init()?;

        let model_params = LlamaModelParams::default()
            .with_n_gpu_layers(config.n_gpu_layers)
            .with_use_mlock(config.use_mlock);
        // Nota: dependendo da versão do llama-cpp-2, use_mmap pode ser configurado
        // via .with_use_mmap(config.use_mmap) se exposto nos bindings.

        let model = LlamaModel::load_from_file(&backend, &config.model_path, &model_params)
            .with_context(|| format!("Falha ao carregar modelo: {}", config.model_path))?;

        let n_embd = model.n_embd() as usize;
        config.embedding_dimension = n_embd as i32;

        println!(
            "Embedder inicializado com sucesso. Dimensão: {}, Batch size: {}",
            n_embd, config.n_batch
        );

        Ok(Self {
            config,
            config_path,
            backend,
            model,
            n_embd,
        })
    }

    pub fn with_default_path() -> Result<Self> {
        Self::new("config/embedder_config.json")
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn embedding_dimension(&self) -> usize {
        self.n_embd
    }

    pub fn generate_embedding(&self, text: &str) -> Result<Vec<f32>> {
        let mut results = self.generate_embeddings(&[text])?;
        Ok(results.pop().unwrap_or_default())
    }

    pub fn generate_embeddings<S: AsRef<str>>(&self, texts: &[S]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }

        let n_threads = if self.config.n_threads <= 0 {
            std::thread::available_parallelism()
                .map(|n| n.get() as i32)
                .unwrap_or(4)
        } else {
            self.config.n_threads
        };

        let ctx_params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(self.config.n_ctx))
            .with_n_batch(self.config.n_batch)
            .with_n_threads(n_threads)
            .with_n_threads_batch(n_threads)
            .with_embeddings(true);

        let mut ctx = self
            .model
            .new_context(&self.backend, ctx_params)
            .context("Falha ao criar contexto de embedding")?;

        let max_batch = self.config.n_batch as usize;
        let mut batch = LlamaBatch::new(max_batch, 1);
        let mut results = Vec::with_capacity(texts.len());

        let mut tokens = Vec::new();

        let vocab = self.model.vocab();

        for text in texts {
            ctx.clear_kv_cache();
            batch.clear();

            vocab.tokenize_into(text.as_ref().as_bytes(), &mut tokens, true, true);

            if tokens.is_empty() {
                results.push(vec![0.0; self.n_embd]);
                continue;
            }

            if tokens.len() > max_batch {
                tokens.truncate(max_batch);
            }

            let last_idx = tokens.len() - 1;
            for (i, &token) in tokens.iter().enumerate() {
                batch.add(token, i as i32, &[0], i == last_idx)?;
            }

            ctx.decode(&mut batch).context("llama_decode falhou")?;

            let embd_slice = ctx
                .embeddings_seq_ith(0)
                .or_else(|_| ctx.embeddings_ith(0))
                .context("Falha ao extrair embeddings do contexto")?;

            let mut embedding = embd_slice.to_vec();
            self.normalize(&mut embedding);
            results.push(embedding);
        }

        Ok(results)
    }

    fn normalize(&self, embedding: &mut [f32]) {
        if self.config.embd_normalize <= 0 {
            return;
        }

        let sum: f64 = embedding.iter().map(|&v| (v as f64) * (v as f64)).sum();
        let norm = sum.sqrt();

        if norm > 1e-6 {
            let scale = if self.config.embd_normalize == 2 {
                (self.n_embd as f64).sqrt() / norm
            } else {
                1.0 / norm
            };

            for val in embedding.iter_mut() {
                *val *= scale as f32;
            }
        }
    }

    pub fn semantic_search<S: AsRef<str>>(
        &self,
        query: &str,
        documents: &[S],
        top_k: usize,
    ) -> Result<Vec<(f64, usize, String)>> {
        if documents.is_empty() {
            return Ok(Vec::new());
        }

        let query_embd = self.generate_embedding(query)?;
        let doc_embds = self.generate_embeddings(documents)?;

        let mut similarities: Vec<(f64, usize, String)> = documents
            .iter()
            .zip(doc_embds.iter())
            .enumerate()
            .map(|(i, (doc, embd))| {
                let sim = Self::cosine_similarity(&query_embd, embd);
                (sim, i, doc.as_ref().to_string())
            })
            .collect();

        // Ordenação decrescente segura contra NaN
        similarities.sort_by(|a, b| b.0.total_cmp(&a.0));

        if top_k > 0 && top_k < similarities.len() {
            similarities.truncate(top_k);
        }

        Ok(similarities)
    }

    pub fn dot_product(a: &[f32], b: &[f32]) -> f64 {
        if a.len() != b.len() {
            return 0.0;
        }
        a.iter()
            .zip(b.iter())
            .map(|(&x, &y)| (x as f64) * (y as f64))
            .sum()
    }

    pub fn magnitude(a: &[f32]) -> f64 {
        a.iter()
            .map(|&x| (x as f64) * (x as f64))
            .sum::<f64>()
            .sqrt()
    }

    pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f64 {
        let mag_a = Self::magnitude(a);
        let mag_b = Self::magnitude(b);
        if mag_a == 0.0 || mag_b == 0.0 {
            return 0.0;
        }
        Self::dot_product(a, b) / (mag_a * mag_b)
    }
}
