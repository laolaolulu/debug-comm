use crate::step::model::FORMS;
use crate::step::basestep::{BaseStep, StepManifestProvider, StepRuntime};
use crate::step::model::{
    find_bytes, parse_hex_end_flag, value_to_bytes, StepManifest, StepManifestData, StepMsg,
};
use serde_json::Value;
use std::collections::HashMap;
use std::net::TcpListener as StdTcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::async_runtime::{self, JoinHandle};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

const READ_BUFFER_SIZE: usize = 1024;

type ClientWriters = Arc<Mutex<HashMap<usize, mpsc::UnboundedSender<Arc<Vec<u8>>>>>>;
type ClientTasks = Arc<Mutex<Vec<JoinHandle<()>>>>;

pub struct TcpServerStep {
    base: BaseStep,
    end_flag: Arc<Option<Vec<u8>>>,
    bind_addr: String,
    port: u16,
    running: Arc<AtomicBool>,
    clients: ClientWriters,
    accept_task: Mutex<Option<JoinHandle<()>>>,
    client_tasks: ClientTasks,
}

impl TcpServerStep {
    /// 在同步启动阶段绑定端口，让占用等错误直接返回工作台。
    fn bind_listener(address: &str) -> Result<TcpListener, String> {
        let std_listener = StdTcpListener::bind(address)
            .map_err(|err| format!("bind {address} failed: {err}"))?;
        std_listener
            .set_nonblocking(true)
            .map_err(|err| format!("set {address} nonblocking failed: {err}"))?;
        // Tauri 同步命令不保证处于 Tokio 上下文，注册套接字时进入应用运行时。
        let runtime = async_runtime::handle();
        let _guard = runtime.inner().enter();
        TcpListener::from_std(std_listener)
            .map_err(|err| format!("create tokio listener {address} failed: {err}"))
    }

    fn publish_received(
        base: &BaseStep,
        buffers: &mut HashMap<String, Vec<u8>>,
        reply: &mpsc::UnboundedSender<Arc<Vec<u8>>>,
        packet_buffer: &mut Vec<u8>,
        end_flag: Option<&[u8]>,
        received: &[u8],
    ) -> Result<(), String> {
        let mut publish = |bytes: &[u8]| -> Result<(), String> {
            for frame in base.workflow.receive_client(&base.node.id, bytes, buffers)? {
                reply.send(Arc::new(frame)).map_err(|err| err.to_string())?;
            }
            Ok(())
        };
        if let Some(flag) = end_flag {
            packet_buffer.extend_from_slice(received);
            while let Some(index) = find_bytes(packet_buffer, flag) {
                let packet_end = index + flag.len();
                let payload = packet_buffer[..packet_end].to_vec();
                packet_buffer.drain(..packet_end);
                publish(&payload)?;
            }
        } else {
            publish(received)?;
        }
        Ok(())
    }
}

impl StepRuntime for TcpServerStep {
    fn create(base: BaseStep) -> Result<Self, String> {
        let end_flag = Arc::new(
            parse_hex_end_flag(base.get_optional_data::<String>("end_flag")?.as_deref()).map_err(
                |err| format!("tcpserverstep[{}] invalid end_flag: {err}", base.node.id),
            )?,
        );
        let bind_addr = base.get_data::<String>("bind_addr")?;
        let port = base.get_data::<u16>("port")?;
        Ok(Self {
            base,
            end_flag,
            bind_addr,
            port,
            running: Arc::new(AtomicBool::new(false)),
            clients: Arc::new(Mutex::new(HashMap::new())),
            accept_task: Mutex::new(None),
            client_tasks: Arc::new(Mutex::new(Vec::new())),
        })
    }

    fn open(&self) -> Result<(), String> {
        if self
            .accept_task
            .lock()
            .map(|task| task.is_some())
            .unwrap_or(false)
        {
            return Ok(());
        }

        let address = format!("{}:{}", self.bind_addr, self.port);
        let listener = Self::bind_listener(&address)?;

        self.running.store(true, Ordering::Relaxed);
        let client_tasks = Arc::clone(&self.client_tasks);
        let base_for_accept = self.base.clone();
        let running_for_accept = Arc::clone(&self.running);
        let clients_for_accept = Arc::clone(&self.clients);
        let end_flag = Arc::clone(&self.end_flag);
        let accept_task = async_runtime::spawn(async move {
            let mut next_client_id = 1_usize;

            while running_for_accept.load(Ordering::Relaxed) {
                let Ok((stream, _addr)) = listener.accept().await else {
                    break;
                };

                let client_id = next_client_id;
                next_client_id += 1;

                let (mut reader, mut writer) = stream.into_split();
                let (client_tx, mut client_rx) = mpsc::unbounded_channel::<Arc<Vec<u8>>>();
                if let Ok(mut clients) = clients_for_accept.lock() {
                    clients.insert(client_id, client_tx.clone());
                }

                let clients_for_reader = Arc::clone(&clients_for_accept);
                let base_for_reader = base_for_accept.clone();
                let end_flag_for_reader = Arc::clone(&end_flag);

                let reader_task = async_runtime::spawn(async move {
                    let mut read_buffer = vec![0_u8; READ_BUFFER_SIZE];
                    let mut packet_buffer = Vec::<u8>::new();
                    let mut buffers = HashMap::new();

                    loop {
                        match reader.read(&mut read_buffer).await {
                            Ok(0) => break,
                            Ok(size) => {
                                if Self::publish_received(
                                    &base_for_reader,
                                    &mut buffers,
                                    &client_tx,
                                    &mut packet_buffer,
                                    end_flag_for_reader.as_deref(),
                                    &read_buffer[..size],
                                )
                                .is_err()
                                {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }

                    if let Ok(mut clients) = clients_for_reader.lock() {
                        clients.remove(&client_id);
                    }
                });

                let writer_task = async_runtime::spawn(async move {
                    while let Some(payload) = client_rx.recv().await {
                        if writer.write_all(&payload).await.is_err() {
                            break;
                        }
                        let _ = writer.flush().await;
                    }
                });

                if let Ok(mut tasks) = client_tasks.lock() {
                    tasks.push(reader_task);
                    tasks.push(writer_task);
                }
            }
        });

        if let Ok(mut task) = self.accept_task.lock() {
            *task = Some(accept_task);
        }

        Ok(())
    }

    fn close(&self) {
        self.running.store(false, Ordering::Relaxed);

        if let Ok(mut task) = self.accept_task.lock() {
            if let Some(handle) = task.take() {
                handle.abort();
            }
        }
        if let Ok(mut tasks) = self.client_tasks.lock() {
            for task in tasks.drain(..) {
                task.abort();
            }
        }
        if let Ok(mut clients) = self.clients.lock() {
            clients.clear();
        }
    }

    fn read_up(&self, step_msg: &StepMsg<Value>) {
        let payload = match value_to_bytes(&step_msg.msg) {
            Ok(payload) => payload,
            Err(err) => {
                eprintln!("tcpserverstep ignored invalid message: {err}");
                return;
            }
        };
        if payload.is_empty() {
            return;
        }

        let payload = Arc::new(payload);
        if let Ok(clients) = self.clients.lock() {
            for client_tx in clients.values() {
                let _ = client_tx.send(Arc::clone(&payload));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_start_binds_and_reports_occupied_port() {
        let listener = TcpServerStep::bind_listener("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        assert!(TcpServerStep::bind_listener(&address).is_err());
        drop(listener);
        TcpServerStep::bind_listener(&address).unwrap();
    }
}

impl StepManifestProvider for TcpServerStep {
    /// 绑定节点表单和编译时提取的初始参数。
    fn manifest() -> StepManifest {
        StepManifest {
            r#type: "TcpServerStep".into(),
            form: include_str!("../../../src/stepForms/TcpServerStep.jsx"),
            data: StepManifestData {
                name: "TCP 服务端".into(),
                description:
                    "监听本地 TCP 端口，接收客户端数据并发布上行消息，读取下行消息后广播写回客户端"
                        .into(),
                params: FORMS["TcpServerStep"].defaults.clone(),
            },
        }
    }
}

impl Drop for TcpServerStep {
    fn drop(&mut self) {
        self.close();
    }
}
