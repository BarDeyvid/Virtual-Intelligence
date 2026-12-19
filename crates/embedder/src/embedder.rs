use std::os::raw::c_int;

pub struct Config {
    model_path: Option<String>, // Path to the model file
    embedding_dimensions: Option<c_int>, // Dimension of output embeddings

    seed: Option<i32>, // Random seed (-1 for random)
    n_ctx: Option<i32>, // Context window size
    n_batch: Option<i32>, // Batch size for processing
    n_threads: Option<i32>, // Number of threads (0 = auto)
    n_gpu_layers: Option<i32>,
    use_mlock: Option<bool>,
    use_mmap: Option<bool>,
    f16_kv: Option<bool>,
    embd_normalize: Option<c_int>, //< Embedding normalization mode (0=none, 1=L2, 2=scaled)
}

