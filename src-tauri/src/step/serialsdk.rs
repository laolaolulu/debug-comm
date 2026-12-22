use super::{
    basestep::{BaseStep, StepManifestProvider, StepRuntime},
    model::{value_to_bytes, MsgType, StepManifest, StepManifestData, StepMsg, FORMS},
};
use laolaolulu_serialport::{Direction, MessageChannel, Options, Session};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Weak,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

// The SDK exposes one virtual data channel. Share it across workflows.
// Monitor subscriptions use a separate reader and never open the target COM device.
static VIRTUAL: Mutex<Option<Hub>> = Mutex::new(None);
static MONITOR: Mutex<Option<Hub>> = Mutex::new(None);
static SESSION: Mutex<Weak<Session>> = Mutex::new(Weak::new());

pub(super) fn session() -> Result<Arc<Session>, String> {
    let mut slot = SESSION.lock().unwrap();
    if let Some(s) = slot.upgrade() {
        return Ok(s);
    }
    use laolaolulu_serialport::ErrorKind;
    let session = Session::initialize(Options::default()).map_err(|e| match e.kind() {
        ErrorKind::TestSigningRequired =>
            "当前驱动为测试签名版本，Windows 未开启测试签名。本次未安装驱动，仅重启无法完成安装。请使用正式签名驱动，或在测试环境按驱动安装说明操作。".to_owned(),
        ErrorKind::RebootRequired =>
            "驱动安装需要重启 Windows。请保存工作，重启后重新启动工作流。".to_owned(),
        ErrorKind::ElevationCancelled => "已取消管理员授权，驱动未安装。".to_owned(),
        ErrorKind::InstallFailed => format!("串口驱动安装失败：{e}"),
        _ => format!("串口 SDK 初始化失败 ({:?})：{e}", e.kind()),
    })?;
    let s = Arc::new(session);
    *slot = Arc::downgrade(&s);
    Ok(s)
}

fn port_number(name: &str) -> Result<u16, String> {
    let name = name.to_ascii_uppercase();
    name.strip_prefix("COM")
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|n| (1..=256).contains(n) && name == format!("COM{n}"))
        .ok_or_else(|| format!("无效串口 {name}，请输入 COM1–COM256"))
}

struct Route {
    base: BaseStep,
    port: u16,
    filter: String,
}

impl Route {
    fn accepts(&self, port: u16, direction: &str) -> bool {
        self.port == port && (self.filter == "both" || self.filter.eq_ignore_ascii_case(direction))
    }
}

type Routes = Arc<Mutex<Vec<Arc<Route>>>>;
struct Packet {
    port: u16,
    direction: &'static str,
    bytes: Vec<u8>,
    meta: Option<Value>,
}

impl Packet {
    fn read(
        session: &Session,
        channel: Option<&MessageChannel>,
        cancel: &AtomicBool,
    ) -> Result<Self, String> {
        if let Some(channel) = channel {
            let m = channel
                .read_message_cancellable(None, cancel)
                .map_err(|e| e.to_string())?;
            return Ok(Self {
                port: m.port,
                direction: "",
                bytes: m.payload,
                meta: None,
            });
        }
        let event = session
            .monitor()
            .read_event_cancellable(None, cancel)
            .map_err(|e| e.to_string())?;
        Self::from_event(event)
    }

    fn from_event(e: laolaolulu_serialport::Event) -> Result<Self, String> {
        let direction = match e.direction {
            Direction::Transmit => "TX",
            Direction::Receive => "RX",
        };
        Ok(Self {
            port: port_number(&e.port_name)?,
            direction,
            bytes: e.payload,
            meta: Some(json!({
                "port": e.port_name, "direction": direction, "pid": e.process_id,
                "flags": e.flags.bits(), "status": e.status, "originalSize": e.original_size
            })),
        })
    }

    fn dispatch(self, routes: &Routes) {
        // Workflow callbacks may reply synchronously, so release the routes lock first.
        let targets = routes
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.accepts(self.port, self.direction))
            .cloned()
            .collect::<Vec<_>>();
        for r in targets {
            if let Err(e) = r.base.workflow.publish_with_monitor(
                &r.base.node.id,
                MsgType::Up,
                &self.bytes,
                self.meta.clone(),
            ) {
                eprintln!("COM{}: {e}", self.port);
            }
        }
    }
}

struct Hub {
    session: Arc<Session>,
    channel: Option<Arc<MessageChannel>>,
    routes: Routes,
    stop: Arc<AtomicBool>,
    reader: JoinHandle<()>,
}

impl Hub {
    fn start(virtual_port: bool) -> Result<Self, String> {
        let session = session()?;
        let channel = if virtual_port {
            Some(Arc::new(
                session
                    .virtual_ports()
                    .open_message_channel()
                    .map_err(|e| format!("打开虚拟串口数据通道失败：{e}"))?,
            ))
        } else {
            None
        };
        let routes = Routes::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (s, ch, list, cancel) = (
            session.clone(),
            channel.clone(),
            routes.clone(),
            stop.clone(),
        );
        let name = if virtual_port {
            "virtual-com"
        } else {
            "serial-monitor"
        };
        let reader = thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                while !cancel.load(Ordering::Acquire) {
                    let packet = match Packet::read(&s, ch.as_deref(), &cancel) {
                        Ok(packet) => packet,
                        Err(e) => {
                            if !cancel.load(Ordering::Acquire) {
                                eprintln!("{name}: {e}");
                            }
                            break;
                        }
                    };
                    packet.dispatch(&list);
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            session,
            channel,
            routes,
            stop,
            reader,
        })
    }

    fn shutdown(self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.reader.join();
    }
}

struct Subscription {
    route: Arc<Route>,
    hub: &'static Mutex<Option<Hub>>,
    writer: Mutex<Option<Arc<MessageChannel>>>,
}

impl Subscription {
    fn new(
        base: BaseStep,
        filter: String,
        hub: &'static Mutex<Option<Hub>>,
    ) -> Result<Self, String> {
        let port = port_number(&base.get_data::<String>("port_name")?)?;
        Ok(Self {
            route: Arc::new(Route { base, port, filter }),
            hub,
            writer: Mutex::new(None),
        })
    }

    fn open(&self) -> Result<(), String> {
        let mut slot = self.hub.lock().unwrap();
        let port = self.route.port;
        if slot.is_none() {
            *slot = Some(Hub::start(std::ptr::eq(self.hub, &VIRTUAL))?);
        }
        let hub = slot.as_ref().unwrap();
        let mut routes = hub.routes.lock().unwrap();
        if hub.reader.is_finished() {
            let empty = routes.is_empty();
            drop(routes);
            if empty {
                slot.take().unwrap().shutdown();
            }
            return Err("串口读取已停止，请停止相关工作流后重试".into());
        }
        if routes.iter().any(|r| Arc::ptr_eq(r, &self.route)) {
            return Ok(());
        }
        let exists = routes.iter().any(|r| r.port == port);
        let result = if let Some(ch) = &hub.channel {
            if exists {
                return Err(format!("COM{port} 已由其他虚拟串口节点创建"));
            }
            hub.session
                .virtual_ports()
                .create_port(Some(port))
                .map(|_| {
                    *self.writer.lock().unwrap() = Some(ch.clone());
                })
        } else if !exists {
            hub.session.monitor().add_port(&format!("COM{port}"))
        } else {
            Ok(())
        };
        if let Err(e) = result {
            let empty = routes.is_empty();
            drop(routes);
            if empty {
                slot.take().unwrap().shutdown();
            }
            return Err(format!("COM{port}：{e}"));
        }
        routes.push(self.route.clone());
        Ok(())
    }

    fn close(&self) {
        let mut slot = self.hub.lock().unwrap();
        let Some(hub) = slot.as_ref() else { return };
        let mut routes = hub.routes.lock().unwrap();
        let Some(i) = routes.iter().position(|r| Arc::ptr_eq(r, &self.route)) else {
            return;
        };
        let port = routes.swap_remove(i).port;
        if !routes.iter().any(|r| r.port == port) {
            let result = if hub.channel.is_some() {
                self.writer.lock().unwrap().take();
                hub.session.virtual_ports().remove_port(port)
            } else {
                hub.session.monitor().remove_port(&format!("COM{port}"))
            };
            if let Err(e) = result {
                eprintln!("释放 COM{port} 失败：{e}");
            }
        }
        let empty = routes.is_empty();
        drop(routes);
        if empty {
            slot.take().unwrap().shutdown();
        }
    }
}

pub struct VirtualSerialPortStep(Subscription);
pub struct SerialMonitorStep(Subscription);

impl StepRuntime for VirtualSerialPortStep {
    fn create(base: BaseStep) -> Result<Self, String> {
        Subscription::new(base, "both".into(), &VIRTUAL).map(Self)
    }
    fn open(&self) -> Result<(), String> {
        self.0.open()
    }
    fn close(&self) {
        self.0.close()
    }
    fn read_up(&self, msg: &StepMsg<Value>) {
        let port = self.0.route.port;
        let bytes = match value_to_bytes(&msg.msg) {
            Ok(bytes) if bytes.is_empty() => return,
            Ok(bytes) => bytes,
            Err(e) => {
                eprintln!("COM{port}: {e}");
                return;
            }
        };
        if let Some(ch) = self.0.writer.lock().unwrap().as_ref() {
            if let Err(e) = ch.write_timeout(port, &bytes, Duration::from_secs(2)) {
                eprintln!("COM{port} 写入失败：{e}");
            }
        }
    }
}

impl StepRuntime for SerialMonitorStep {
    fn create(base: BaseStep) -> Result<Self, String> {
        let filter = base.get_data::<String>("direction")?;
        if !matches!(filter.as_str(), "both" | "tx" | "rx") {
            return Err("无效监控方向".into());
        }
        Subscription::new(base, filter, &MONITOR).map(Self)
    }
    fn open(&self) -> Result<(), String> {
        self.0.open()
    }
    fn close(&self) {
        self.0.close()
    }
}

macro_rules! manifest {
    ($ty:ident,$name:literal,$description:literal) => {
        impl StepManifestProvider for $ty {
            fn manifest() -> StepManifest {
                StepManifest {
                    r#type: stringify!($ty).into(),
                    form: include_str!(concat!("../../../src/stepForms/", stringify!($ty), ".jsx")),
                    data: StepManifestData {
                        name: $name.into(),
                        description: $description.into(),
                        params: FORMS[stringify!($ty)].defaults.clone(),
                    },
                }
            }
        }
    };
}
manifest!(
    VirtualSerialPortStep,
    "虚拟串口",
    "启动时创建虚拟 COM 口，与外部程序双向收发，停止时移除"
);
manifest!(
    SerialMonitorStep,
    "串口监控",
    "只读监控指定串口的发送和接收数据"
);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn port_config() {
        assert_eq!(port_number("com1"), Ok(1));
        assert_eq!(port_number("COM256"), Ok(256));
        for s in ["COM0", "COM03", "COM257", "COM+2", "COM", "3"] {
            assert!(port_number(s).is_err());
        }
    }
    #[test]
    fn routing_and_metadata() {
        use crate::step::workflow::Workflow;
        let flow = Arc::new(Workflow {
            definition: serde_json::from_value(json!({"id":"sdk-test","name":"SDK","edges":[{"source":"display","target":"monitor"}]})).unwrap(),
            steps: Default::default(), app:None
        });
        #[derive(Default)]
        struct Capture(Mutex<Vec<StepMsg<Value>>>);
        impl StepRuntime for Capture {
            fn create(_: BaseStep) -> Result<Self, String> {
                Ok(Self::default())
            }
            fn read_down(&self, msg: &StepMsg<Value>) {
                self.0.lock().unwrap().push(msg.clone());
            }
        }
        let capture = Arc::new(Capture::default());
        flow.steps
            .write()
            .unwrap()
            .insert("display".into(), capture.clone());
        let base=BaseStep::new(Arc::new(serde_json::from_value(json!({
            "id":"monitor","type":"SerialMonitorStep","data":{"name":"monitor","description":"","port_name":"COM3","direction":"tx"}
        })).unwrap()),flow.clone());
        let node = SerialMonitorStep::create(base).unwrap();
        let routes = Arc::new(Mutex::new(vec![node.0.route.clone()]));
        for (port, direction) in [(4, "TX"), (3, "RX"), (3, "TX")] {
            Packet {
                port,
                direction,
                bytes: vec![0, 255],
                meta: Some(json!({"direction":direction})),
            }
            .dispatch(&routes);
        }
        let items = capture.0.lock().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].msg, json!([0, 255]));
        assert_eq!(items[0].monitor.as_ref().unwrap()["direction"], "TX");
    }

    #[test]
    #[ignore = "requires installed Windows drivers"]
    fn driver_session() {
        let s = session().unwrap();
        s.virtual_ports().query_ports().unwrap();
        s.monitor().query_ports().unwrap();
    }

    #[test]
    fn form_defaults() {
        assert_eq!(
            VirtualSerialPortStep::manifest().data.params["port_name"],
            "COM20"
        );
        assert_eq!(
            SerialMonitorStep::manifest().data.params["direction"],
            "both"
        );
    }
}
