//! Live checks against the public Hugging Face API.
//!
//! Ignored by default so the offline suite stays offline; run them on purpose with
//! `cargo test --test live_hub -- --ignored --nocapture`.

use sonus::domain::model::RepoId;
use sonus::domain::ports::ModelHub as _;
use sonus::infrastructure::hf_client::HuggingFaceClient;

#[tokio::test]
#[ignore = "reaches the public Hugging Face API"]
async fn the_reference_repository_lists_its_files() {
    let client = HuggingFaceClient::new().expect("the client builds without the network");
    let repo = RepoId::parse("istupakov/parakeet-tdt-0.6b-v2-onnx").expect("valid id");

    let files = client
        .list_files(&repo)
        .await
        .expect("the catalogue is public");

    println!("{} files in {repo}", files.len());
    for file in &files {
        println!("  {:>14}  {}", file.size_bytes().get(), file.name());
    }

    assert!(!files.is_empty());
    assert!(
        files.iter().any(|file| file.is_onnx()),
        "the repo ships a graph"
    );
    assert!(
        files
            .iter()
            .any(|file| file.name().ends_with(".txt") || file.name().ends_with(".json")),
        "the repo ships its vocabulary or tokenizer"
    );
}

#[tokio::test]
#[ignore = "reaches the public Hugging Face API"]
async fn an_unknown_repository_reports_a_failure_instead_of_an_empty_list() {
    let client = HuggingFaceClient::new().expect("the client builds without the network");
    let repo = RepoId::parse("row0902/this-repository-does-not-exist").expect("valid id");

    assert!(client.list_files(&repo).await.is_err());
}
