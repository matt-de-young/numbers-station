//! Generates the gRPC code and the reflection descriptor set from `proto/`
//! with `protox`, a protobuf compiler written in Rust, so building needs
//! neither `protoc` nor `buf`.

use std::path::PathBuf;
use std::{env, fs};

use prost::Message;

const PROTO_ROOT: &str = "../proto";
const PROTOS: &[&str] = &["numbers/v1/numbers_service.proto"];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed={PROTO_ROOT}");

    let fds = protox::compile(PROTOS, [PROTO_ROOT])?;
    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    fs::write(out_dir.join("numbers.v1.binpb"), fds.encode_to_vec())?;
    tonic_prost_build::configure().compile_fds(fds)?;
    Ok(())
}
