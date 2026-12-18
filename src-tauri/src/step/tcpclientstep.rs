use crate::step::model::form_spec;
use crate::step::basestep::{BaseStep, StepManifestProvider, StepRuntime};
use crate::step::model::{
    find_bytes, parse_hex_end_flag, value_to_bytes, StepManifest, StepManifestData, StepMsg,
};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::async_runtime::{self, JoinHandle};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::net::TcpStream;
use tokio::sync::Mutex as AsyncMutex;

pub struct TcpClientStep {
    base: BaseStep,
    end_flag: Option<Vec<u8>>,
    host: String,
    port: u16,
    running: Arc<AtomicBool>,
    writer: Arc<AsyncMutex<Option<OwnedWriteHalf>>>,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl TcpClientStep {
    fn publish_received(
        base: &BaseStep,
        packet_buffer: &mut Vec<u8>,
        end_flag: Option<&[u8]>,
        received: &[u8],
    ) -> Result<(), String> {
        if let Some(flag) = end_flag {
            packet_buffer.extend_from_slice(received);
            while let Some(index) = find_bytes(packet_buffer, flag) {
                let packet_end = index + flag.len();
                let payload = packet_buffer[..packet_end].to_vec();
                packet_buffer.drain(..packet_end);
                base.write_up(payload)?;
            }
        } else {
            base.write_up(received.to_vec())?;
        }
        Ok(())
    }
}

impl StepRuntime for TcpClientStep {
    fn create(base: BaseStep) -> Result<Self, String> {
        let end_flag = parse_hex_end_flag(base.get_optional_data::<String>("end_flag")?.as_deref())
            .map_err(|err| format!("tcpclientstep[{}] invalid end_flag: {err}", base.node.id))?;
        let host = base.get_data::<String>("host")?;
        let port = base.get_data::<u16>("port")?;

        Ok(Self {
            base,
            end_flag,
            host,
            port,
            running: Arc::new(AtomicBool::new(false)),
            writer: Arc::new(AsyncMutex::new(None)),
            task: Mutex::new(None),
        })
    }

    fn open(&self) -> Result<(), String> {
        if self.task.lock().map(|task| task.is_some()).unwrap_or(false) {
            return Ok(());
        }

        self.running.store(true, Ordering::Relaxed);
        let address = format!("{}:{}", self.host, self.port);
        let running = Arc::clone(&self.running);
        let base = self.base.clone();
        let end_flag = self.end_flag.clone();
        let writer_for_task = Arc::clone(&self.writer);
        let (init_tx, init_rx) = mpsc::channel::<Result<(), String>>();
        let task = async_runtime::spawn(async move {
            let stream = match TcpStream::connect(&address).await {
                Ok(stream) => stream,
                Err(err) => {
                    let _ = init_tx.send(Err(format!("connect {address} failed: {err}")));
                    return;
                }
            };

            let (mut reader, writer) = stream.into_split();
            *writer_for_task.lock().await = Some(writer);
            if init_tx.send(Ok(())).is_err() {
                return;
            }

            let mut read_buffer = vec![0_u8; 1024];
            let mut packet_buffer = Vec::<u8>::new();

            while running.load(Ordering::Relaxed) {
                match reader.read(&mut read_buffer).await {
                    Ok(0) => break,
                    Ok(size) => {
                        if Self::publish_received(
                            &base,
                            &mut packet_buffer,
                            end_flag.as_deref(),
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

            *writer_for_task.lock().await = None;
        });

        match init_rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                task.abort();
                self.running.store(false, Ordering::Relaxed);
                return Err(err);
            }
            Err(RecvTimeoutError::Timeout) => {
                task.abort();
                self.running.store(false, Ordering::Relaxed);
                return Err(format!(
                    "connect {}:{} failed: timed out",
                    self.host, self.port
                ));
            }
            Err(RecvTimeoutError::Disconnected) => {
                task.abort();
                self.running.store(false, Ordering::Relaxed);
                return Err(format!(
                    "connect {}:{} failed: task stopped",
                    self.host, self.port
                ));
            }
        }

        if let Ok(mut current_task) = self.task.lock() {
            *current_task = Some(task);
        }
        Ok(())
    }

    fn close(&self) {
        self.running.store(false, Ordering::Relaxed);

        if let Ok(mut task) = self.task.lock() {
            if let Some(handle) = task.take() {
                handle.abort();
            }
        }

        let writer = Arc::clone(&self.writer);
        async_runtime::spawn(async move {
            *writer.lock().await = None;
        });
    }

    fn read_up(&self, step_msg: &StepMsg<Value>) {
        let payload = match value_to_bytes(&step_msg.msg) {
            Ok(payload) => payload,
            Err(err) => {
                eprintln!("tcpclientstep ignored invalid message: {err}");
                return;
            }
        };
        if payload.is_empty() {
            return;
        }

        let writer = Arc::clone(&self.writer);
        async_runtime::spawn(async move {
            let mut current_writer = writer.lock().await;
            let Some(writer) = current_writer.as_mut() else {
                return;
            };
            if writer.write_all(&payload).await.is_ok() {
                let _ = writer.flush().await;
            }
        });
    }
}

impl StepManifestProvider for TcpClientStep {
    /// 绑定节点表单和编译时提取的初始参数。
    fn manifest() -> StepManifest {
        StepManifest {
            r#type: "TcpClientStep".into(),
            form: include_str!("../../../src/stepForms/TcpClientStep.jsx"),
            data: StepManifestData {
                name: "TCP 客户端".into(),
                description:
                    "主动连接远端 TCP 服务，读取上级消息并写入连接，读到返回数据后向上级发布".into(),
                params: form_spec("TcpClientStep").defaults.clone(),
            },
        }
    }
}

impl Drop for TcpClientStep {
    fn drop(&mut self) {
        self.close();
    }
}
