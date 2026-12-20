use super::*;
use crownos_ipc::{ServiceBuilder, blocking, postcard};
use std::time::Instant;

#[tokio::test]
async fn fresh_answer_then_focus_loss_then_revocation() -> Result<(), Box<dyn std::error::Error>> {
    let socket = std::env::temp_dir().join(format!("suja-fresh-{}", std::process::id()));
    std::fs::create_dir(&socket)?;
    let mut server = ServiceBuilder::new(context_protocol::SERVICE)
        .directory(&socket)
        .build()?;
    let worker = std::thread::spawn(move || {
        let mut count = 0;
        blocking::serve(&mut server, |server, peer, message| {
            let request: focused_v1 = postcard::from_bytes(&message.payload)?;
            count += 1;
            assert_eq!(request.start, count % 2 == 1);
            if count == 204 {
                server.reply_err(
                    peer,
                    message.req_id,
                    &RemoteError::new(RemoteError::UNAUTHORIZED, "revoked"),
                )?;
                return Ok(false);
            }
            let response = if request.start {
                FocusedReply::Pending
            } else if count == 202 {
                FocusedReply::Unavailable
            } else {
                FocusedReply::Accessibility {
                    lines: vec![
                        "$ cargo check".into(),
                        "error: could not compile `foo`".into(),
                    ],
                }
            };
            server.reply(
                peer,
                message.req_id,
                &postcard::to_stdvec(&response)?,
                Vec::new(),
            )?;
            Ok(true)
        })
    });
    let ask = || async {
        let client = AsyncClient::connect_in(&socket, context_protocol::SERVICE)?;
        tokio::time::timeout(Duration::from_secs(1), read(client))
            .await
            .map_err(|_| Failure::TimedOut)?
    };
    let mut times = Vec::new();
    for _ in 0..100 {
        let started = Instant::now();
        assert_eq!(
            ask().await,
            Ok("Terminal line 2 says could not compile foo.".to_owned())
        );
        times.push(started.elapsed());
    }
    assert_eq!(ask().await, Err(Failure::Unavailable));
    assert_eq!(ask().await, Err(Failure::Denied));
    worker.join().map_err(|_| "fake server failed")??;
    std::fs::remove_dir_all(&socket)?;
    times.sort_unstable();
    eprintln!("client p50 {:?} p95 {:?}", times.get(50), times.get(95));
    Ok(())
}
