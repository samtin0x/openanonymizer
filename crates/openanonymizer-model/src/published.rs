//! The published model (the judge and its name tagger): its Hugging Face repository, the revision this engine
//! downloads, and the SHA-256 and size of each of its files. A new model version is a change to this module alone.
//!
//! The SHA-256 of each file is what guarantees its bytes: a file whose digest or size differs is never kept, from
//! whatever revision or mirror it came.
use crate::download::{ModelFile, Release};

/// The Hugging Face repository of the model (BUSL-1.1, like the engine).
pub const REPO: &str = "openanonymizer/openanonymizer-model";

/// The revision of [`REPO`] the files are downloaded from: a branch name or, for a release, the commit hash of the
/// upload. It also names the model's cache directory (`judge/<revision>`).
pub const REVISION: &str = "0660a2bba0fadc8e161172f899d329326098f0be";

/// The files of the model, each with its SHA-256 and size.
pub const FILES: &[ModelFile] = &[
    ModelFile {
        name: "model_int8.onnx",
        sha256: "74aaba2fa335bddf2daa4a3770f048e8620aa9de82b4d1a6588abcb585436587",
        size: 336_033_946,
    },
    ModelFile {
        name: "tokenizer.json",
        sha256: "b7c3dd928f1e48cb67c2af5f9f7754e20704ed2ea20e7cb0b30ada3a4140532b",
        size: 17_098_339,
    },
    ModelFile {
        name: "config.json",
        sha256: "bcf3b83a308dc680f95268fd4ac5b41b1a22f12c66d0ef290df7f5fbe763674d",
        size: 1_531,
    },
];

/// The model this engine uses.
pub const JUDGE: Release = Release { repo: REPO, revision: REVISION, files: FILES };
