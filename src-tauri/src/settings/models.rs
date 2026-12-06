//! Fixed catalog of supported local ONNX models.
//!
//! The catalog records which models ship with the application and which may
//! be downloaded explicitly. Resolution checks an explicit environment
//! variable first, then the app-data `models/` directory, then application
//! resources. Absolute paths stay in Rust.

use std::path::{Path, PathBuf};

use crate::db::models::EmbeddingModel;
use crate::diarize::{
    EMBEDDING_MODEL_ID, ENV_EMBEDDING_MODEL, ENV_SEGMENTATION_MODEL, MODEL_VERSION,
    SEGMENTATION_MODEL_ID,
};

use super::EnvSettings;

/// One supported model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelDefinition {
    pub id: &'static str,
    pub label: &'static str,
    pub version: &'static str,
    pub dim: i64,
    pub license: &'static str,
    pub license_url: &'static str,
    pub file_name: &'static str,
    /// The model is part of the installer and is found in app resources.
    pub bundled: bool,
    /// The user may download this model explicitly from the pinned URL.
    pub downloadable: bool,
}

pub static SEGMENTATION: ModelDefinition = ModelDefinition {
    id: SEGMENTATION_MODEL_ID,
    label: "Pyannote segmentation 3.0",
    version: MODEL_VERSION,
    dim: 0,
    license: "MIT",
    license_url: "https://huggingface.co/pyannote/segmentation-3.0",
    file_name: "pyannote-segmentation-3.0.onnx",
    bundled: true,
    downloadable: false,
};

pub static EMBEDDINGS: [ModelDefinition; 3] = [
    ModelDefinition {
        id: EMBEDDING_MODEL_ID,
        label: "WeSpeaker ResNet34-LM",
        version: MODEL_VERSION,
        dim: 256,
        license: "CC-BY-4.0",
        license_url: "https://creativecommons.org/licenses/by/4.0/",
        file_name: "wespeaker-resnet34-lm.onnx",
        bundled: true,
        downloadable: false,
    },
    ModelDefinition {
        id: "campplus-en-voxceleb",
        label: "CAM++ English",
        version: MODEL_VERSION,
        dim: 512,
        license: "Apache-2.0",
        license_url: "https://www.apache.org/licenses/LICENSE-2.0",
        file_name: "campplus-en-voxceleb.onnx",
        bundled: false,
        downloadable: true,
    },
    ModelDefinition {
        id: "eres2netv2-zh-cn",
        label: "ERes2NetV2 Chinese",
        version: MODEL_VERSION,
        dim: 192,
        license: "Apache-2.0",
        license_url: "https://www.apache.org/licenses/LICENSE-2.0",
        file_name: "eres2netv2-zh-cn.onnx",
        bundled: false,
        downloadable: true,
    },
];

/// The catalog default. It is also the ID the registry already uses.
pub fn default_embedding() -> &'static ModelDefinition {
    &EMBEDDINGS[0]
}

/// Look up an embedding model by ID.
pub fn embedding_definition(id: &str) -> Option<&'static ModelDefinition> {
    EMBEDDINGS.iter().find(|model| model.id == id)
}

/// One resolved model option. `path` never leaves Rust.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelOption {
    pub definition: &'static ModelDefinition,
    pub path: Option<PathBuf>,
    pub installed: bool,
    pub compatible: bool,
    pub active: bool,
    pub size_bytes: u64,
}

/// Paths and options resolved for the current configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelResolution {
    pub segmentation: ModelOption,
    pub embeddings: Vec<ModelOption>,
    pub active: &'static ModelDefinition,
}

impl ModelResolution {
    pub fn active_embedding(&self) -> Option<&ModelOption> {
        self.embeddings.iter().find(|option| option.active)
    }

    pub fn segmentation_path(&self) -> Option<&Path> {
        self.segmentation.path.as_deref()
    }

    pub fn embedding_path(&self) -> Option<&Path> {
        self.active_embedding()
            .and_then(|option| option.path.as_deref())
    }

    pub fn compatible(&self) -> bool {
        self.segmentation.installed
            && self
                .active_embedding()
                .is_some_and(|option| option.installed && option.compatible)
    }
}

/// Resolve the catalog for the active model, or the catalog default when the
/// registry is still empty.
pub fn resolve(
    active_model: Option<&EmbeddingModel>,
    env: &EnvSettings,
    app_data_dir: &Path,
    resource_dir: Option<&Path>,
) -> ModelResolution {
    let active = active_model
        .and_then(|model| embedding_definition(&model.model))
        .unwrap_or_else(default_embedding);

    let segmentation = resolve_one(
        &SEGMENTATION,
        env.get(ENV_SEGMENTATION_MODEL).as_deref().map(Path::new),
        app_data_dir,
        resource_dir,
        true,
    );

    let env_embedding = env.get(ENV_EMBEDDING_MODEL);
    let embeddings = EMBEDDINGS
        .iter()
        .map(|definition| {
            let env_path = if definition.id == active.id {
                env_embedding.as_deref().map(Path::new)
            } else {
                None
            };
            let mut option = resolve_one(
                definition,
                env_path,
                app_data_dir,
                resource_dir,
                definition.id == active.id,
            );
            option.compatible = option.installed;
            option
        })
        .collect();

    ModelResolution {
        segmentation,
        embeddings,
        active,
    }
}

fn resolve_one(
    definition: &'static ModelDefinition,
    env_path: Option<&Path>,
    app_data_dir: &Path,
    resource_dir: Option<&Path>,
    active: bool,
) -> ModelOption {
    let path = if let Some(path) = env_path {
        inspect(path)
    } else {
        let mut candidates = vec![app_data_dir.join("models").join(definition.file_name)];
        if let Some(resource) = resource_dir {
            candidates.push(resource.join("models").join(definition.file_name));
        }
        candidates.iter().find_map(|candidate| inspect(candidate))
    };

    match path {
        Some((path, size_bytes)) => ModelOption {
            definition,
            path: Some(path),
            installed: true,
            compatible: true,
            active,
            size_bytes,
        },
        None => ModelOption {
            definition,
            path: None,
            installed: false,
            compatible: false,
            active,
            size_bytes: 0,
        },
    }
}

/// A model file must be a regular, non-empty file. Symlinks and directories are
/// rejected so a model path cannot escape the configured directory.
fn inspect(path: &Path) -> Option<(PathBuf, u64)> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.file_type().is_file() || metadata.len() == 0 {
        return None;
    }
    Some((path.to_path_buf(), metadata.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn write(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("parent");
        }
        fs::write(path, b"synthetic model").expect("write");
    }

    #[test]
    fn catalog_is_fixed_and_default_is_wespeaker() {
        assert_eq!(default_embedding().id, "wespeaker-resnet34-lm");
        assert_eq!(default_embedding().dim, 256);
        assert_eq!(EMBEDDINGS.len(), 3);
        assert!(embedding_definition("campplus-en-voxceleb").is_some());
        assert!(embedding_definition("unknown").is_none());
    }

    #[test]
    fn env_has_priority_over_directories() {
        let temp = TempDir::new().expect("temp");
        let app_data = temp.path().join("app");
        let env_dir = temp.path().join("env");
        let env_embedding = env_dir.join("custom.onnx");
        write(&env_embedding);
        write(&app_data.join("models").join(default_embedding().file_name));

        let env = EnvSettings::from_pairs([(ENV_EMBEDDING_MODEL, env_embedding.to_str().unwrap())]);
        let resolved = resolve(None, &env, &app_data, None);
        assert_eq!(resolved.embedding_path(), Some(env_embedding.as_path()));
        assert!(resolved.embeddings[0].installed);
    }

    #[test]
    fn fallback_to_app_data_and_resources() {
        let temp = TempDir::new().expect("temp");
        let app_data = temp.path().join("app");
        let resources = temp.path().join("resources");
        write(&resources.join("models").join(default_embedding().file_name));
        let env = EnvSettings::default();
        let resolved = resolve(None, &env, &app_data, Some(&resources));
        assert!(resolved.embeddings[0].installed);
        assert!(resolved.segmentation_path().is_none());
    }

    #[test]
    fn symlinks_directories_and_empty_files_are_invalid() {
        let temp = TempDir::new().expect("temp");
        let app_data = temp.path().join("app");
        let models = app_data.join("models");
        fs::create_dir_all(models.join(default_embedding().file_name)).expect("dir");
        let env = EnvSettings::default();
        assert!(!resolve(None, &env, &app_data, None).embeddings[0].installed);

        fs::remove_dir_all(models.join(default_embedding().file_name)).expect("remove dir");
        write(&models.join(default_embedding().file_name));
        fs::write(models.join(default_embedding().file_name), b"").expect("empty");
        assert!(!resolve(None, &env, &app_data, None).embeddings[0].installed);

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let target = temp.path().join("target.onnx");
            write(&target);
            let link = models.join(default_embedding().file_name);
            fs::remove_file(&link).expect("remove");
            symlink(&target, &link).expect("symlink");
            assert!(!resolve(None, &env, &app_data, None).embeddings[0].installed);
        }
    }

    #[test]
    fn active_model_selects_the_option() {
        let temp = TempDir::new().expect("temp");
        let app_data = temp.path().join("app");
        write(&app_data.join("models").join(default_embedding().file_name));
        let model = EmbeddingModel {
            model: "campplus-en-voxceleb".to_string(),
            version: "1".to_string(),
            dim: 512,
        };
        let resolved = resolve(Some(&model), &EnvSettings::default(), &app_data, None);
        assert_eq!(resolved.active.id, "campplus-en-voxceleb");
        assert!(!resolved.embeddings[0].active);
        assert!(resolved.embeddings[1].active);
    }
}
