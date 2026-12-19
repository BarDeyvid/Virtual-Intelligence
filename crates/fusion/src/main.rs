use embedder::Embedder;
use fusion::{WeightedFusion};

fn main() {
    let embedder = Embedder::with_default_path().expect("Falha ao inicializar Embedder");
    let weighted = WeightedFusion::new(&embedder);

    let pergunta = weighted.detect_emotion_from_input("estou feliz hoje");

    println!("{pergunta}");
}
