fn main() -> Result<(), Box<dyn std::error::Error>> {
    tonic_prost_build::configure()
        .build_server(true)
        .build_client(true)
        .compile_protos(
            &[
                "../../proto/cln/node.proto",
                "../../proto/ember/orchestrator.proto",
            ],
            &["../../proto/cln", "../../proto/ember"],
        )?;
    Ok(())
}
