//! Generated from `proto/`. Do not edit `gen/` or `numbers.v1.binpb` by hand; regenerate with:
//!
//! ```sh
//! buf generate
//! buf build --as-file-descriptor-set -o numbers-service/src/numbers.v1.binpb
//! ```

#[allow(clippy::all)]
pub mod numbers {
    include!("gen/numbers/v1/numbers.v1.rs");
}
pub use numbers::*;

/// Descriptor set for gRPC reflection, including imports (e.g. `google/protobuf/timestamp.proto`).
pub(crate) const FILE_DESCRIPTOR_SET: &[u8] = include_bytes!("numbers.v1.binpb");

#[cfg(test)]
mod tests {
    use super::FILE_DESCRIPTOR_SET;
    use prost::Message;

    #[test]
    fn file_descriptor_set_includes_service_and_imports() {
        let fds = prost_types::FileDescriptorSet::decode(FILE_DESCRIPTOR_SET).unwrap();
        let names: Vec<_> = fds.file.iter().map(|f| f.name()).collect();
        assert!(names.contains(&"numbers/v1/numbers_service.proto"));
        assert!(names.contains(&"google/protobuf/timestamp.proto"));
    }
}
