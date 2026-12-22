use std::{io, net::SocketAddr};

fn config(listen: SocketAddr) -> rumqttd::Config {
    serde_json::from_value(serde_json::json!({
        "id": 0,
        "router": {
            "max_connections": 128, "max_outgoing_packet_count": 100,
            "max_segment_size": 1048576, "max_segment_count": 4
        },
        "v4": {"debug": {
            "name": "debug", "listen": listen, "next_connection_delay_ms": 1,
            "connections": {
                "connection_timeout_ms": 5000, "max_payload_size": 1048576,
                "max_inflight_count": 100, "dynamic_filters": true
            }
        }}
    }))
    .expect("invalid MQTT broker settings")
}

// Broker::start owns blocking worker threads. The parent holds the stdin pipe
// open for the workflow's lifetime, including when the app exits unexpectedly.
pub fn run() {
    let Some(addr) = std::env::args().nth(2).and_then(|s| s.parse().ok()) else {
        return;
    };
    std::thread::spawn(|| {
        let _ = io::stdin().read_line(&mut String::new());
        std::process::exit(0);
    });
    if let Err(err) = rumqttd::Broker::new(config(addr)).start() {
        eprintln!("MQTT broker: {err}");
        std::process::exit(1);
    }
}

#[test]
fn parses_listener() {
    let addr = "127.0.0.1:1883".parse().unwrap();
    assert_eq!(config(addr).v4.unwrap()["debug"].listen, addr);
}
