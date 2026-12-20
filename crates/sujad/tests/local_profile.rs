use std::net::TcpListener;
use std::process::Command;

#[test]
fn starts_closed_and_never_contacts_a_remote_fallback() -> anyhow::Result<()> {
    let provider = TcpListener::bind("127.0.0.1:0")?;
    provider.set_nonblocking(true)?;
    let root = std::env::temp_dir().join(format!("suja-profile-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    let config = root.join("crownos");
    std::fs::create_dir(&config)?;
    let mut daemon = Command::new(env!("CARGO_BIN_EXE_sujad"));
    daemon
        .env("XDG_CONFIG_HOME", &root)
        .env("RUST_LOG", "trace");
    let disabled = daemon.output()?;
    assert!(disabled.status.success());
    assert!(String::from_utf8(disabled.stderr)?.contains("microphone_consent"));
    let remote = format!(
        r#"OpenAiCompatible(base_url: "http://{}/v1", model: "canary12135")"#,
        provider.local_addr()?
    );
    std::fs::write(
        config.join("suja.ron"),
        format!(
            r#"(
        microphone_consent: true, log_level: Trace,
        model_file: "missing-test.gguf", min_free_vram_mib: 0,
        model: (base: {remote}, base_fallback: {remote}),
    )"#
        ),
    )?;
    let enabled = daemon.arg("--local-only").output()?;
    std::fs::remove_dir_all(root)?;
    assert!(!enabled.status.success());
    let errors = String::from_utf8(enabled.stderr)?;
    assert!(errors.contains("missing-test.gguf"), "{errors}");
    assert!(!errors.contains("canary12135"));
    assert!(
        matches!(provider.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
    );
    Ok(())
}
