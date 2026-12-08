#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredBinding {
    pub harness_id: String,
    pub native_session_id: String,
    pub cwd: String,
}
