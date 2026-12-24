use crate::step::basestep::{BaseStep, StepManifestProvider, StepRuntime};
use crate::step::model::{
    extract_frames, parse_hex_end_flag, value_to_bytes, StepManifest, StepManifestData, StepMsg,
    FORMS,
};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self as std_mpsc, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::async_runtime::{self, JoinHandle};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

pub struct TcpClientStep {
    base: BaseStep,
    end_flag: Option<Vec<u8>>,
    host: String,
    port: u16,
    running: Arc<AtomicBool>,
    writer_tx: Arc<Mutex<Option<mpsc::UnboundedSender<Vec<u8>>>>>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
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
            for payload in extract_frames(packet_buffer, flag) {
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
            writer_tx: Arc::new(Mutex::new(None)),
            tasks: Mutex::new(Vec::new()),
        })
    }

    fn open(&self) -> Result<(), String> {
        if self
            .tasks
            .lock()
            .map(|tasks| !tasks.is_empty())
            .unwrap_or(false)
        {
            return Ok(());
        }

        self.running.store(true, Ordering::Relaxed);
        let address = format!("{}:{}", self.host, self.port);
        let running = Arc::clone(&self.running);
        let base = self.base.clone();
        let end_flag = self.end_flag.clone();
        let writer_tx_slot = Arc::clone(&self.writer_tx);
        let (init_tx, init_rx) = std_mpsc::channel::<Result<JoinHandle<()>, String>>();
        let read_task = async_runtime::spawn(async move {
            let stream = match TcpStream::connect(&address).await {
                Ok(stream) => stream,
                Err(err) => {
                    let _ = init_tx.send(Err(format!("connect {address} failed: {err}")));
                    return;
                }
            };

            let (mut reader, mut writer) = stream.into_split();
            let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
            if let Ok(mut slot) = writer_tx_slot.lock() {
                *slot = Some(tx);
            }
            let write_task = async_runtime::spawn(async move {
                while let Some(payload) = rx.recv().await {
                    if writer.write_all(&payload).await.is_err() {
                        break;
                    }
                    let _ = writer.flush().await;
                }
            });
            if init_tx.send(Ok(write_task)).is_err() {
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

            if let Ok(mut slot) = writer_tx_slot.lock() {
                *slot = None;
            }
        });

        let write_task = match init_rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(write_task)) => write_task,
            Ok(Err(err)) => {
                read_task.abort();
                self.running.store(false, Ordering::Relaxed);
                return Err(err);
            }
            Err(RecvTimeoutError::Timeout) => {
                read_task.abort();
                self.running.store(false, Ordering::Relaxed);
                return Err(format!(
                    "connect {}:{} failed: timed out",
                    self.host, self.port
                ));
            }
            Err(RecvTimeoutError::Disconnected) => {
                read_task.abort();
                self.running.store(false, Ordering::Relaxed);
                return Err(format!(
                    "connect {}:{} failed: task stopped",
                    self.host, self.port
                ));
            }
        };

        if let Ok(mut tasks) = self.tasks.lock() {
            tasks.push(read_task);
            tasks.push(write_task);
        }
        Ok(())
    }

    fn close(&self) {
        self.running.store(false, Ordering::Relaxed);

        if let Ok(mut slot) = self.writer_tx.lock() {
            *slot = None;
        }
        if let Ok(mut tasks) = self.tasks.lock() {
            for handle in tasks.drain(..) {
                handle.abort();
            }
        }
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

        if let Ok(slot) = self.writer_tx.lock() {
            if let Some(tx) = slot.as_ref() {
                let _ = tx.send(payload);
            }
        }
    }
}

impl StepManifestProvider for TcpClientStep {
    /// 绑定编译时提取的初始参数。
    fn manifest() -> StepManifest {
        StepManifest {
            r#type: "TcpClientStep".into(),
            data: StepManifestData {
                name: "TCP 客户端".into(),
                description:
                    "主动连接远端 TCP 服务，读取上级消息并写入连接，读到返回数据后向上级发布".into(),
                params: FORMS["TcpClientStep"].defaults.clone(),
            },
        }
    }
}

impl Drop for TcpClientStep {
    fn drop(&mut self) {
        self.close();
    }
}
