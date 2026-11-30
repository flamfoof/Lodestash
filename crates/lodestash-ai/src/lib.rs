//! AI pipeline: local (ONNX/Ollama) and cloud (Claude) taggers + embedders.
//! Spec: docs/AI-PIPELINE.md, docs/IDENTIFICATION-AND-SEARCH.md §3-4

pub mod clap;
pub mod clap_tags;
pub mod embedder;
pub mod endpoint;
pub mod image_tags;
pub mod ollama;
pub mod onnx;
pub mod openai;
pub mod outbound;
pub mod runtime;
pub mod siglip;
pub mod tagger;
pub mod worker;
pub mod zeroshot;
