//! Chat Completions アダプタの診断文（設計書 02-01「Authentication information」）。

pub const PROVIDER: &str = "The provider rejected or could not complete the request.";
pub const INVALID_REQUEST: &str = "Could not build the provider request.";
pub const INVALID_RESPONSE: &str = super::super::text::INVALID_RESPONSE;
pub const CANCELLED: &str = "The provider request was cancelled.";
