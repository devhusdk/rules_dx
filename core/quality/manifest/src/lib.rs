//! The YAML and Kubernetes manifest readers that the quality adapter and exec share.

/// Checks that a manifest file is YAML or JSON and splits it into Kubernetes documents.
pub mod kubernetes_preflight;
pub mod rendered;
/// Scans YAML text and indexes the position of every JSON pointer in it.
pub mod yaml_index;
