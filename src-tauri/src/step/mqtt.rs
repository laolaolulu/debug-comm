use super::basestep::{BaseStep, StepRuntime};
use super::model::{value_to_bytes, StepManifest, StepManifestData, StepMsg, FORMS};
use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, QoS, SubscribeReasonCode};
use serde_json::Value;
use std::{
    net::{SocketAddr, TcpListener},
    process::{Child, Command, Stdio},
    sync::{mpsc, Mutex},
    time::Duration,
};
use tauri::async_runtime::{self, JoinHandle};

pub fn manifest(server: bool) -> StepManifest {
    let (kind, name, form) = if server {
        (
            "MqttServerStep",
            "MQTT 服务端",
            include_str!("../../../src/stepForms/MqttServerStep.jsx"),
        )
    } else {
        (
            "MqttClientStep",
            "MQTT 客户端",
            include_str!("../../../src/stepForms/MqttClientStep.jsx"),
        )
    };
    StepManifest {
        r#type: kind.into(),
        form,
        data: StepManifestData {
            name: name.into(),
            description: if server {
                "启动匿名 MQTT 3.1.1 Broker，直接监听指定 IP 和端口"
            } else {
                "连接 MQTT 3.1.1 Broker，按主题发布和订阅数据"
            }
            .into(),
            params: FORMS[kind].defaults.clone(),
        },
    }
}

struct Broker(Child);
impl Drop for Broker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn launch(addr: SocketAddr) -> Result<Broker, String> {
    // Fail early rather than attaching to an unrelated broker on a busy port.
    drop(TcpListener::bind(addr).map_err(|e| format!("MQTT {addr}: {e}"))?);
    let mut cmd = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.arg("--mqtt-broker")
        .arg(addr.to_string())
        .stdin(Stdio::piped())
        .spawn()
        .map(Broker)
        .map_err(|e| e.to_string())
}

struct Session {
    client: AsyncClient,
    task: JoinHandle<()>,
    _broker: Option<Broker>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub struct MqttStep {
    base: BaseStep,
    listen: Option<SocketAddr>,
    options: MqttOptions,
    publish: String,
    subscribe: String,
    qos: QoS,
    session: Mutex<Option<Session>>,
}

fn valid_topic(s: &str, filter: bool) -> bool {
    if s.is_empty() || s.len() > 65535 || s.contains('\0') {
        return false;
    }
    let mut levels = s.split('/').peekable();
    while let Some(level) = levels.next() {
        match level {
            "+" if filter => (),
            "#" if filter && levels.peek().is_none() => (),
            _ if level.contains(['#', '+']) => return false,
            _ => (),
        }
    }
    true
}

impl StepRuntime for MqttStep {
    fn create(base: BaseStep) -> Result<Self, String> {
        let mut host = base.get_data::<String>("host")?.trim().to_owned();
        let port = base.get_data::<u16>("port")?;
        if host.is_empty() || port == 0 {
            return Err("Invalid MQTT address".into());
        }
        let listen = if base.node.r#type == "MqttServerStep" {
            let addr = SocketAddr::new(host.parse().map_err(|_| "Invalid MQTT listen IP")?, port);
            if addr.ip().is_unspecified() {
                host = if addr.is_ipv4() { "127.0.0.1" } else { "::1" }.into();
            }
            Some(addr)
        } else {
            None
        };
        let publish = base.get_data::<String>("publish")?;
        let subscribe = base
            .get_optional_data::<String>("subscribe")?
            .unwrap_or_default();
        if !valid_topic(&publish, false)
            || (!subscribe.is_empty() && !valid_topic(&subscribe, true))
        {
            return Err("Invalid MQTT topic or subscription filter".into());
        }
        let qos = match base.get_data::<u8>("qos")? {
            0 => QoS::AtMostOnce,
            1 => QoS::AtLeastOnce,
            2 => QoS::ExactlyOnce,
            _ => return Err("Invalid MQTT QoS".into()),
        };
        let id = base
            .get_optional_data::<String>("clientId")?
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("debug-{}-{}", std::process::id(), base.node.id));
        let mut options = MqttOptions::new(id, host, port);
        options.set_max_packet_size(1048576, 1048576);
        if let Some(user) = base
            .get_optional_data::<String>("username")?
            .filter(|s| !s.is_empty())
        {
            options.set_credentials(
                user,
                base.get_optional_data::<String>("password")?
                    .unwrap_or_default(),
            );
        }
        Ok(Self {
            base,
            listen,
            options,
            publish,
            subscribe,
            qos,
            session: Mutex::new(None),
        })
    }

    fn open(&self) -> Result<(), String> {
        let mut slot = self.session.lock().map_err(|_| "MQTT lock failed")?;
        if slot.is_some() {
            return Ok(());
        }
        let broker = self.listen.map(launch).transpose()?;
        let (client, mut events) = AsyncClient::new(self.options.clone(), 128);
        let subscriber = client.clone();
        let filter = self.subscribe.clone();
        let qos = self.qos;
        let base = self.base.clone();
        let local = broker.is_some();
        let (tx, rx) = mpsc::channel();
        let task = async_runtime::spawn(async move {
            let mut started = false;
            loop {
                let result = match events.poll().await {
                    Ok(Event::Incoming(Incoming::ConnAck(_))) if filter.is_empty() => Ok(()),
                    Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                        match subscriber.try_subscribe(filter.clone(), qos) {
                            Ok(()) => continue,
                            Err(e) => Err(e.to_string()),
                        }
                    }
                    Ok(Event::Incoming(Incoming::SubAck(ack))) => {
                        if matches!(
                            ack.return_codes.first(),
                            Some(SubscribeReasonCode::Success(_))
                        ) {
                            Ok(())
                        } else {
                            Err("MQTT subscription rejected".into())
                        }
                    }
                    Ok(Event::Incoming(Incoming::Publish(p))) => {
                        let _ = base.write_up(p.payload.to_vec());
                        continue;
                    }
                    Ok(_) => continue,
                    Err(_) if local && !started => {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        continue;
                    }
                    Err(e) => Err(e.to_string()),
                };
                if !started {
                    started = result.is_ok();
                    if tx.send(result).is_err() || !started {
                        return;
                    }
                } else if let Err(e) = result {
                    eprintln!("MQTT {}: {e}", base.node.id);
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        });
        let mut session = Session {
            client,
            task,
            _broker: broker,
        };
        let result = rx.recv_timeout(Duration::from_secs(5));
        if let Some(b) = session._broker.as_mut() {
            if let Some(status) = b.0.try_wait().map_err(|e| e.to_string())? {
                return Err(format!("MQTT broker exited: {status}"));
            }
        }
        result.map_err(|e| format!("MQTT startup: {e}"))??;
        *slot = Some(session);
        Ok(())
    }
    fn close(&self) {
        if let Ok(mut slot) = self.session.lock() {
            slot.take();
        }
    }
    fn read_up(&self, msg: &StepMsg<Value>) {
        let Ok(payload) = value_to_bytes(&msg.msg) else {
            return;
        };
        if let Ok(slot) = self.session.lock() {
            if let Some(s) = slot.as_ref() {
                if let Err(e) = s
                    .client
                    .try_publish(self.publish.clone(), self.qos, false, payload)
                {
                    eprintln!("MQTT publish failed: {e}");
                }
            }
        }
    }
}

#[test]
fn mqtt_topics() {
    assert!(valid_topic("debug/+/temp/#", true));
    assert!(!valid_topic("debug/#/temp", true));
    assert!(!valid_topic("a+", true));
    assert!(!valid_topic("debug/+", false));
    assert!(valid_topic("debug/in", false));
}
