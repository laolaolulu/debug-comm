use crate::step::model::form_spec;
use crate::step::basestep::{BaseStep, StepManifestProvider, StepRuntime};
use crate::step::model::{
    find_bytes, parse_hex_end_flag, value_to_bytes, StepManifest, StepManifestData, StepMsg,
};
use serde_json::Value;
use std::io::{ErrorKind, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::async_runtime::{self, JoinHandle};

pub struct SerialPortStep {
    base: BaseStep,
    end_flag: Option<Vec<u8>>,
    port_name: String,
    baud_rate: u32,
    data_bits: serialport::DataBits,
    stop_bits: serialport::StopBits,
    parity: serialport::Parity,
    flow_control: serialport::FlowControl,
    running: Arc<AtomicBool>,
    writer: Arc<Mutex<Option<Box<dyn serialport::SerialPort>>>>,
    read_task: Mutex<Option<JoinHandle<()>>>,
}

impl SerialPortStep {
    fn parse_data_bits(value: u8) -> Result<serialport::DataBits, String> {
        match value {
            5 => Ok(serialport::DataBits::Five),
            6 => Ok(serialport::DataBits::Six),
            7 => Ok(serialport::DataBits::Seven),
            8 => Ok(serialport::DataBits::Eight),
            _ => Err(format!("unsupported data_bits: {value}")),
        }
    }

    fn parse_stop_bits(value: u8) -> Result<serialport::StopBits, String> {
        match value {
            1 => Ok(serialport::StopBits::One),
            2 => Ok(serialport::StopBits::Two),
            _ => Err(format!("unsupported stop_bits: {value}")),
        }
    }

    fn parse_parity(value: &str) -> Result<serialport::Parity, String> {
        match value.to_lowercase().as_str() {
            "none" | "no" => Ok(serialport::Parity::None),
            "odd" => Ok(serialport::Parity::Odd),
            "even" => Ok(serialport::Parity::Even),
            _ => Err(format!("unsupported parity: {value}")),
        }
    }

    fn parse_flow_control(value: &str) -> Result<serialport::FlowControl, String> {
        match value.to_lowercase().as_str() {
            "none" | "no" => Ok(serialport::FlowControl::None),
            "software" | "xonxoff" => Ok(serialport::FlowControl::Software),
            "hardware" | "rtscts" => Ok(serialport::FlowControl::Hardware),
            _ => Err(format!("unsupported flow_control: {value}")),
        }
    }
}

impl StepRuntime for SerialPortStep {
    fn create(base: BaseStep) -> Result<Self, String> {
        let end_flag = parse_hex_end_flag(base.get_optional_data::<String>("end_flag")?.as_deref())
            .map_err(|err| format!("serialportstep[{}] invalid end_flag: {err}", base.node.id))?;
        let port_name = base.get_data::<String>("port_name")?;
        let baud_rate = base.get_data::<u32>("baud_rate")?;
        let data_bits = Self::parse_data_bits(base.get_data::<u8>("data_bits")?)?;
        let stop_bits = Self::parse_stop_bits(base.get_data::<u8>("stop_bits")?)?;
        let parity = Self::parse_parity(&base.get_data::<String>("parity")?)?;
        let flow_control = Self::parse_flow_control(&base.get_data::<String>("flow_control")?)?;

        Ok(Self {
            base,
            end_flag,
            port_name,
            baud_rate,
            data_bits,
            stop_bits,
            parity,
            flow_control,
            running: Arc::new(AtomicBool::new(false)),
            writer: Arc::new(Mutex::new(None)),
            read_task: Mutex::new(None),
        })
    }

    fn open(&self) -> Result<(), String> {
        if self
            .read_task
            .lock()
            .map(|task| task.is_some())
            .unwrap_or(false)
        {
            return Ok(());
        }

        let writer = serialport::new(&self.port_name, self.baud_rate)
            .data_bits(self.data_bits)
            .stop_bits(self.stop_bits)
            .parity(self.parity)
            .flow_control(self.flow_control)
            .timeout(Duration::from_millis(100))
            .open()
            .map_err(|err| format!("open serial port {} failed: {err}", self.port_name))?;
        let mut reader = writer
            .try_clone()
            .map_err(|err| format!("clone serial port {} failed: {err}", self.port_name))?;

        if let Ok(mut current_writer) = self.writer.lock() {
            *current_writer = Some(writer);
        }

        self.running.store(true, Ordering::Relaxed);
        let base = self.base.clone();
        let running_for_read = Arc::clone(&self.running);
        let end_flag = self.end_flag.clone();
        let read_task = async_runtime::spawn_blocking(move || {
            let mut buffer = vec![0_u8; 1024];
            let mut packet_buffer = Vec::<u8>::new();
            let mut raw_buffer = Vec::<u8>::new();
            let mut last_receive_time: Option<Instant> = None;
            let coalesce_timeout = Duration::from_millis(50);

            while running_for_read.load(Ordering::Relaxed) {
                if end_flag.is_none() {
                    if let Some(last_time) = last_receive_time {
                        if last_time.elapsed() >= coalesce_timeout && !raw_buffer.is_empty() {
                            let payload = raw_buffer.split_off(0);
                            last_receive_time = None;
                            if base.write_up(payload).is_err() {
                                return;
                            }
                        }
                    }
                }

                match reader.read(&mut buffer) {
                    Ok(size) if size > 0 => {
                        let received = &buffer[..size];

                        if let Some(flag) = &end_flag {
                            packet_buffer.extend_from_slice(received);
                            while let Some(index) = find_bytes(&packet_buffer, flag) {
                                let packet_end = index + flag.len();
                                let payload = packet_buffer[..packet_end].to_vec();
                                packet_buffer.drain(..packet_end);
                                if base.write_up(payload).is_err() {
                                    return;
                                }
                            }
                        } else {
                            raw_buffer.extend_from_slice(received);
                            last_receive_time = Some(Instant::now());
                        }
                    }
                    Ok(_) => continue,
                    Err(err) if err.kind() == ErrorKind::TimedOut => continue,
                    Err(_) => break,
                }
            }
        });

        if let Ok(mut task) = self.read_task.lock() {
            *task = Some(read_task);
        }

        Ok(())
    }

    fn close(&self) {
        self.running.store(false, Ordering::Relaxed);

        if let Ok(mut task) = self.read_task.lock() {
            if let Some(handle) = task.take() {
                handle.abort();
            }
        }
        if let Ok(mut writer) = self.writer.lock() {
            *writer = None;
        }
    }

    fn read_up(&self, step_msg: &StepMsg<Value>) {
        let payload = match value_to_bytes(&step_msg.msg) {
            Ok(payload) => payload,
            Err(err) => {
                eprintln!("serialportstep ignored invalid message: {err}");
                return;
            }
        };
        if payload.is_empty() {
            return;
        }

        if let Ok(mut current_port) = self.writer.lock() {
            let Some(port) = current_port.as_mut() else {
                return;
            };
            let _ = port.write_all(&payload);
            let _ = port.flush();
        }
    }
}

impl StepManifestProvider for SerialPortStep {
    /// 绑定节点表单和编译时提取的初始参数。
    fn manifest() -> StepManifest {
        StepManifest {
            r#type: "SerialPortStep".into(),
            form: include_str!("../../../src/stepForms/SerialPortStep.jsx"),
            data: StepManifestData {
                name: "串口通信".into(),
                description: "读取上级消息并写入串口，串口收到数据后再向上级发布消息".into(),
                params: form_spec("SerialPortStep").defaults.clone(),
            },
        }
    }
}

impl Drop for SerialPortStep {
    fn drop(&mut self) {
        self.close();
    }
}
