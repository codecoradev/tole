//! ring is the only TLS provider (no aws-lc); ureq and reqwest panic at the first TLS use without one, so every ureq agent is built through `agent_config_builder`.
#[allow(deprecated)] // ring is the deliberate provider: no aws-lc in the tree; rustls 0.23 has no other ring constructor
pub(crate) fn ensure_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default(); // Err: the embedder's provider stays
}
pub(crate) fn agent_config_builder() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ensure_provider();
    ureq::Agent::config_builder()
}
