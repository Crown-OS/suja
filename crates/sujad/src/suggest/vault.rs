//! The secret names in the vault. Never a value.

use std::collections::BTreeSet;
use std::time::Duration;

use crownos_ipc::adapter::tokio::AsyncClient;
use secrets_protocol::secrets;

const LIST_TIMEOUT: Duration = Duration::from_millis(150);

/// The names in crownos-secretsd. Empty when it is not running, is locked or
/// does not answer in time: the pills then do not offer to fill from Secrets.
pub async fn vault_names() -> BTreeSet<String> {
    let names = async {
        let mut daemon = AsyncClient::connect(secrets::SERVICE).ok()?;
        let secrets = daemon
            .call::<secrets::list>(&secrets::list {}, Vec::new())
            .await
            .ok()?;
        Some(
            secrets
                .into_iter()
                .map(|meta| meta.name.as_str().to_owned())
                .collect(),
        )
    };
    tokio::time::timeout(LIST_TIMEOUT, names)
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
}
