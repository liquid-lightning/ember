fn main() -> Result<(), Box<dyn std::error::Error>> {
    // The protos live outside this crate, where cargo doesn't look for
    // changes on its own: without this, edits to them leave stale code.
    println!("cargo:rerun-if-changed=../../proto");
    tonic_prost_build::configure()
        .build_server(true)
        .build_client(true)
        .compile_protos(
            &[
                "../../proto/cln/node.proto",
                "../../proto/cln/assetswap.proto",
                "../../proto/ember/scheduler.proto",
                "../../proto/ember/assets.proto",
                "../../proto/ember/explorer.proto",
                "../../proto/ember/wake.proto",
            ],
            &["../../proto/cln", "../../proto/ember"],
        )?;
    Ok(())
}
