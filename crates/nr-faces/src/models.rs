//! Where the model files are: `NR_MODELS`, a `models/` folder next to the binary, or the
//! repository's `models/` when running from a source checkout.

use std::path::{Path, PathBuf};

pub const YUNET: &str = "face_detection_yunet_2023mar.onnx";
pub const SFACE: &str = "face_recognition_sface_2021dec.onnx";

/// How to get the models, for messages when they are missing.
pub const FETCH: &str = "tools/fetch-models.sh";

/// True when `dir` holds both model files.
pub fn complete(dir: &Path) -> bool {
    dir.join(YUNET).is_file() && dir.join(SFACE).is_file()
}

/// The first folder holding both models; `NR_MODELS`, when set, is the only one tried.
pub fn find() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("NR_MODELS") {
        let dir = PathBuf::from(dir);
        return complete(&dir).then_some(dir);
    }
    candidates().into_iter().find(|d| complete(d))
}

fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_owned))
    {
        out.push(exe_dir.join("models"));
        // Packaged apps keep resources one level up (macOS Contents/Resources, Linux resources/).
        out.push(exe_dir.join("../Resources/models"));
        out.push(exe_dir.join("../resources/models"));
    }
    out.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models"));
    out
}
