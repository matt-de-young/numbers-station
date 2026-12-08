//! Code generated from `proto/` at build time (see `build.rs`).

/// Generated messages, client and server for the `numbers.v1` package.
#[allow(
    clippy::all,
    clippy::pedantic,
    unreachable_pub,
    missing_debug_implementations,
    reason = "generated code"
)]
pub mod numbers {
    tonic::include_proto!("numbers.v1");
}

/// Descriptor set for gRPC reflection, including imports (e.g. `google/protobuf/timestamp.proto`).
pub(crate) const FILE_DESCRIPTOR_SET: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/numbers.v1.binpb"));

#[cfg(test)]
mod tests {
    use super::FILE_DESCRIPTOR_SET;
    use prost::Message;

    #[test]
    fn file_descriptor_set_includes_service_and_imports() {
        let fds = prost_types::FileDescriptorSet::decode(FILE_DESCRIPTOR_SET).unwrap();
        let names: Vec<_> = fds
            .file
            .iter()
            .map(prost_types::FileDescriptorProto::name)
            .collect();
        assert!(names.contains(&"numbers/v1/numbers_service.proto"));
        assert!(names.contains(&"google/protobuf/timestamp.proto"));
    }
}
