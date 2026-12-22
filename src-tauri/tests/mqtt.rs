use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, QoS};
use std::{
    net::TcpListener,
    process::{Command, Stdio},
    time::Duration,
};

#[test]
fn broker_roundtrip_and_shutdown() {
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut broker = Command::new(env!("CARGO_BIN_EXE_debug-comm"))
        .arg("--mqtt-broker")
        .arg(addr.to_string())
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let received = runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(8), async {
            let (client, mut events) =
                AsyncClient::new(MqttOptions::new("roundtrip", "127.0.0.1", addr.port()), 10);
            loop {
                match events.poll().await {
                    Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                        client.subscribe("debug/+", QoS::AtLeastOnce).await.unwrap()
                    }
                    Ok(Event::Incoming(Incoming::SubAck(_))) => client
                        .publish("debug/in", QoS::AtLeastOnce, false, vec![0, 255, 42])
                        .await
                        .unwrap(),
                    Ok(Event::Incoming(Incoming::Publish(p))) => break p.payload.to_vec(),
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                    _ => (),
                }
            }
        })
        .await
    });
    drop(broker.stdin.take());
    for _ in 0..100 {
        if let Some(status) = broker.try_wait().unwrap() {
            assert!(status.success());
            assert_eq!(received.unwrap(), vec![0, 255, 42]);
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = broker.kill();
    let _ = broker.wait();
    panic!("broker did not exit after closing stdin");
}
