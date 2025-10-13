use http::StatusCode;
use ocm_types::error::Error;

#[cfg(feature = "ogcapi")]
pub mod ogcapi;

pub trait ResourceRepo: Clone + Send + Sync {
    type Item: Resource + Send;

    fn get_resource(
        &self,
        resource_id: &str,
    ) -> impl Future<Output = Result<Self::Item, ResourceError>> + Send;
}

#[derive(Debug)]
pub enum ResourceError {
    /// Provided resource id is not valid for this resource repo.
    // FIXME cleanup .0 is source error as string
    InvalidResourceId(String),
    /// Requested resource not valid for this resource repo.
    // FIXME cleanup .0 is source error as string
    InvalidResource(String),
    NotFound,
    Io(std::io::Error),
}

impl From<ResourceError> for Error {
    fn from(value: ResourceError) -> Self {
        match value {
            ResourceError::InvalidResourceId(id_error) => Error {
                message: format!("Id is invalid: {id_error}"),
                validation_errors: vec![],
            },
            ResourceError::InvalidResource(resource_error) => Error {
                message: format!("Resource was found but is invalid: {resource_error}"),
                validation_errors: vec![],
            },
            ResourceError::NotFound => Error {
                message: "Resource was not found".to_string(),
                validation_errors: vec![],
            },
            ResourceError::Io(error) => Error {
                message: format!("Resource could not be accessed: {error}"),
                validation_errors: vec![],
            },
        }
    }
}

impl ResourceError {
    pub fn status_code(&self) -> StatusCode {
        match self {
            ResourceError::InvalidResourceId(_) => StatusCode::NOT_ACCEPTABLE,
            ResourceError::InvalidResource(_) => StatusCode::BAD_GATEWAY,
            ResourceError::NotFound => StatusCode::NOT_FOUND,
            ResourceError::Io(_) => StatusCode::BAD_GATEWAY,
        }
    }
}

impl From<std::io::Error> for ResourceError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

/// the piece of data or interaction to which access is being granted, including but not
/// limited to: a file or folder, a video call, a contact, a printer queue, etc.
pub trait Resource: Clone {
    fn uri(&self) -> &str;
    /// Display Name of this resource e.g. "Examplefolder"
    fn name(&self) -> &str;
    /// A supported resource type (file, folder, calendar, contact, ...)
    // FIXME is this an attribute of a resource, a resource repo or a protocol??
    // apparently "file" is used equivalent to "webdav" ??
    fn resource_type(&self) -> &str;
}

pub mod fs {
    use std::path::PathBuf;

    use super::{Resource, ResourceError, ResourceRepo};

    #[derive(Debug, Clone)]
    pub struct Fs {
        base_path: PathBuf,
    }

    impl Fs {
        pub fn new(base_path: impl Into<PathBuf>) -> Self {
            Self {
                base_path: base_path.into(),
            }
        }
    }

    impl ResourceRepo for Fs {
        type Item = FsResource;

        async fn get_resource(
            &self,
            resource_id: &str,
        ) -> Result<FsResource, super::ResourceError> {
            let path: PathBuf = resource_id.into();
            dbg!(&path);
            let path = path.canonicalize()?;
            dbg!(&path);

            if !path.starts_with(self.base_path.as_path()) || !path.exists() || path.is_symlink() {
                // FIXME this should provide some information why it was not found?
                return Err(ResourceError::NotFound);
            }

            FsResource::try_from((path, &self.base_path))
        }
    }

    #[derive(Debug, Clone)]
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

        fn resource_type(&self) -> &str {
            match self {
                FsResource::File(_) => "file",
                FsResource::Dir(_) => "folder",
            }
        }
    }
}
