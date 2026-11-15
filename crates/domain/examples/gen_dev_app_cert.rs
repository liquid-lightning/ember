//! Generates a throwaway CA + "app" identity cert pair for local
//! development, without needing a running Postgres instance. For a real
//! deployment, use `ember-cli gen-app-cert --database-url ...` instead, so
//! the app cert chains to the CA that deployment's `ember-server` actually
//! trusts (see `bin/cli/src/args.rs`'s `GenAppCert` command).
//!
//! Writes three files to the given output directory: `ca.pem`,
//! `app-cert.pem`, `app-key.pem`.

use std::path::PathBuf;

use domain::ca::CertificateAuthority;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&out_dir)?;

    let ca = CertificateAuthority::generate()?;
    let app_cert = ca.issue_app_cert()?;

    std::fs::write(out_dir.join("ca.pem"), ca.ca_cert_pem())?;
    std::fs::write(out_dir.join("app-cert.pem"), &app_cert.cert_pem)?;
    std::fs::write(out_dir.join("app-key.pem"), &app_cert.key_pem)?;

    println!(
        "wrote ca.pem, app-cert.pem, app-key.pem to {}",
        out_dir.display()
    );
    Ok(())
}
