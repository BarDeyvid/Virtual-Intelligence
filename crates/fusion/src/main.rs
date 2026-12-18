use fusion::{Embedder, WeightedFusion};

fn main() {
    let weighted = WeightedFusion::new(&Embedder);

    let pergunta = weighted.detect_emotion_from_input("estou feliz hoje");

    println!("{pergunta}");
}
