use std::{error::Error, fmt};

pub type Result<T> = std::result::Result<T, SdkError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdkError(pub String);

impl SdkError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for SdkError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for SdkError {}

impl From<std::io::Error> for SdkError {
    fn from(error: std::io::Error) -> Self {
        Self(error.to_string())
    }
}

impl From<serde_json::Error> for SdkError {
    fn from(error: serde_json::Error) -> Self {
        Self(error.to_string())
    }
}

impl From<reqwest::Error> for SdkError {
    fn from(error: reqwest::Error) -> Self {
        Self(error.without_url().to_string())
    }
}

pub(crate) fn validate_json_size<T: serde::Serialize>(
    value: &T,
    limit: usize,
    label: &str,
) -> Result<usize> {
    struct CountingWriter {
        written: usize,
        limit: usize,
        exceeded: bool,
    }
    impl std::io::Write for CountingWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if bytes.len() > self.limit.saturating_sub(self.written) {
                self.exceeded = true;
                return Err(std::io::Error::other("serialized value exceeds size limit"));
            }
            self.written += bytes.len();
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let mut writer = CountingWriter {
        written: 0,
        limit,
        exceeded: false,
    };
    match serde_json::to_writer(&mut writer, value) {
        Ok(()) => Ok(writer.written),
        Err(_) if writer.exceeded => Err(SdkError::new(format!(
            "{label} exceeded the {limit}-byte limit"
        ))),
        Err(error) => Err(SdkError::from(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validates_serialized_json_size_without_allocating_an_oversized_buffer() {
        assert!(validate_json_size(&json!({"ok": true}), 12, "fixture").is_ok());
        assert!(validate_json_size(&json!({"value": "too long"}), 8, "fixture").is_err());
    }
}
