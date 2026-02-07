// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Provide access to sharable resources on this instance.
//!
//! This module contains implementations of the
//! [Resource](opencloudmesh::drivers::resources::Resource) and
//! [ResourceRepo](opencloudmesh::drivers::resources::ResourceRepo) traits
//! in [opencloudmesh] which can be used to build an OCM enabled service.

#[cfg(feature = "ogcapi")]
pub mod ogcapi;

/// Sharable resources from the local filesystem.
pub mod fs {
    use std::path::PathBuf;

    use opencloudmesh::drivers::resources::{Resource, ResourceError, ResourceRepo};
    use serde::Serialize;

    /// Folder on the local filesystem from within which subfolders or files can be shared.
    #[derive(Debug, Clone)]
    pub struct Fs {
        base_path: PathBuf,
    }

    impl Fs {
        /// Create a [ResourceRepo] based on a folder in the local filesystem.
        pub fn new(base_path: impl Into<PathBuf>) -> Self {
            Self {
                base_path: base_path.into(),
            }
        }
    }

    impl ResourceRepo for Fs {
        type Item = FsResource;

        /// Get a resource by an identifier specific to this ResourceRepo. 
        /// The `resource_id` must be a relative path within the `base_path` of this Fs ResourceRepo.
        async fn get_resource(&self, resource_id: &str) -> Result<FsResource, ResourceError> {
            let path: PathBuf = resource_id.into();
            let path = path.canonicalize()?;

            if !path.starts_with(self.base_path.as_path()) || !path.exists() || path.is_symlink() {
                // FIXME this should provide some information why it was not found?
                return Err(ResourceError::NotFound);
            }

            FsResource::try_from((path, &self.base_path))
        }

        fn resource_types(&self) -> &'static [&'static str] {
            &["file", "folder"]
        }
    }

    /// Shareable File or Folder on the local filesystem.
    #[derive(Debug, Clone, Serialize)]
    pub enum FsResource {
        File(PathBuf),
        Dir(PathBuf),
    }

    // TODO this should be private
    impl TryFrom<(PathBuf, &PathBuf)> for FsResource {
        type Error = ResourceError;

        fn try_from((value, base_path): (PathBuf, &PathBuf)) -> Result<Self, Self::Error> {
            if value.starts_with(base_path) && value.exists() && !value.is_symlink() {
                if value.is_file() {
                    Ok(Self::File(value.to_path_buf()))
                } else if value.is_dir() {
                    Ok(Self::Dir(value.to_path_buf()))
                } else {
                    Err(ResourceError::NotFound)
                }
            } else {
                Err(ResourceError::NotFound)
            }
        }
    }

    impl Resource for FsResource {
        const RESOURCE_TYPE: &str = "file";

        fn uri(&self) -> &str {
            match self {
                // FIXME this will fail on some paths!
                FsResource::File(path_buf) => path_buf,
                FsResource::Dir(path_buf) => path_buf,
            }
            .as_path()
            .as_os_str()
            .to_str()
            .unwrap()
        }

        fn name(&self) -> &str {
            match self {
                FsResource::File(path_buf) => path_buf,
                FsResource::Dir(path_buf) => path_buf,
            }
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
        }
    }
}
