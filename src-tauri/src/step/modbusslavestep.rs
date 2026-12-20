use super::modbus::{parse_config, ModbusConfig};
use super::model::{value_to_bytes, StepMsg};
use crate::step::basestep::{BaseStep, StepManifestProvider, StepRuntime};
use crate::step::model::FORMS;
use crate::step::model::{StepManifest, StepManifestData};
use serde_json::Value;
use tauri::Emitter;

pub struct ModbusSlaveStep {
    pub base: BaseStep,
    config: ModbusConfig,
    slave: slave::Slave,
    changes: std::sync::Mutex<super::modbus::Changes>,
}

impl StepRuntime for ModbusSlaveStep {
    /// 从站只建立寄存器地址空间，等待请求。
    fn create(base: BaseStep) -> Result<Self, String> {
        let config = parse_config(&base)?;
        let slave = slave::Slave::new(&config)?;
        Ok(Self {
            base,
            config,
            slave,
            changes: Default::default(),
        })
    }

    /// 上级挂载后再首次发布本站的完整快照。
    fn ready(&self) {
        let _ = self.report();
    }

    /// 上级可模拟修改四个区，整批更新后只发布一次变化。
    fn read_up(&self, msg: &StepMsg<Value>) {
        let Ok(bytes) = value_to_bytes(&msg.msg) else {
            return;
        };
        let writes = self.config.writes(&bytes);
        if !writes.is_empty() && self.slave.apply(writes).is_ok() {
            let _ = self.report();
        }
    }

    /// TCP 服务端为每条连接提供独立缓冲区，响应走原连接。
    fn read_connection(&self, msg: &StepMsg<Value>, buffer: &mut Vec<u8>) -> Vec<Vec<u8>> {
        let Ok(bytes) = value_to_bytes(&msg.msg) else {
            return Vec::new();
        };
        self.finish_slave_request(self.slave.receive(buffer, &bytes))
    }

    /// 串口或 TCP 客户端沿请求来源应答。
    fn read_down(&self, msg: &StepMsg<Value>) {
        let Ok(bytes) = value_to_bytes(&msg.msg) else {
            return;
        };
        let frames = self.finish_slave_request(self.slave.receive_port(&msg.step_id, &bytes));
        let source = self
            .base
            .workflow
            .steps
            .read()
            .ok()
            .and_then(|steps| steps.get(&msg.step_id).cloned());
        if let Some(port) = source {
            for frame in frames {
                port.read_up(&StepMsg {
                    monitor: None,
                    step_id: self.base.node.id.clone(),
                    action: super::model::MsgType::Down,
                    to_step: Some(msg.step_id.clone()),
                    msg: serde_json::json!(frame),
                });
            }
        }
    }
}

impl ModbusSlaveStep {
    /// 快照与上次通知比较后释放锁，再向工作流发布，允许脚本回写。
    fn report(&self) -> Result<std::collections::HashMap<usize, String>, String> {
        let (values, bytes) = {
            let mut changes = self.changes.lock().map_err(|_| "从站上报锁异常")?;
            let values = self.slave.snapshot(&self.config)?;
            let items = changes.collect(
                &self.config,
                (0..self.config.registers.len())
                    .filter_map(|i| values.get(&i).map(|v| (i, v.as_str()))),
            );
            (values, super::modbus::encode_changes(&items))
        };
        if !bytes.is_empty() {
            if let Some(app) = &self.base.workflow.app {
                let _ = app.emit(
                    "modbus-slave-values",
                    serde_json::json!({
                        "workflowId": self.base.workflow.definition.id,
                        "stepId": self.base.node.id,
                        "values": values,
                    }),
                );
            }
            self.base.write_up(bytes)?;
        }
        Ok(values)
    }

    /// 外部设备写入后同步上级节点及工作台。
    fn finish_slave_request(&self, (frames, changed): (Vec<Vec<u8>>, bool)) -> Vec<Vec<u8>> {
        if changed {
            let _ = self.report();
        }
        frames
    }

    /// 工作台仅更新本机从站数据，不生成主动写报文。
    pub fn slave_values(
        &self,
        edit: Option<(usize, String)>,
    ) -> Result<std::collections::HashMap<usize, String>, String> {
        let slave = &self.slave;
        if let Some((index, text)) = edit {
            let row = self.config.registers.get(index).ok_or("寄存器不存在")?;
            slave.update(&self.config, row, text.trim())?;
            return self.report();
        }
        slave.snapshot(&self.config)
    }
}

impl StepManifestProvider for ModbusSlaveStep {
    /// 绑定独立节点类型及其编译期表单默认值。
    fn manifest() -> StepManifest {
        StepManifest {
            r#type: "ModbusSlaveStep".into(),
            form: include_str!("../../../src/stepForms/ModbusSlaveStep.jsx"),
            data: StepManifestData {
                name: "Modbus 从站".into(),
                description: "响应主站读写请求，维护本站寄存器数据。".into(),
                params: FORMS["ModbusSlaveStep"].defaults.clone(),
            },
        }
    }
}

pub(super) mod slave {
    use crate::step::modbus::{
        decode_number, ModbusConfig, ModbusMode, ModbusRegisterConfig, RegisterDataType,
    };
    use modbus_core::{
        rtu, tcp, Coils, Data, Exception, ExceptionResponse, FunctionCode, Request, Response,
        ResponsePdu,
    };
    use std::collections::HashMap;
    use std::sync::{Mutex, RwLock};

    pub(in crate::step) struct Slave {
        unit: u8,
        tcp: bool,
        values: RwLock<HashMap<(u8, u16), u16>>,
        ports: Mutex<HashMap<String, Vec<u8>>>,
    }

    impl Slave {
        /// 按功能码隔离四个地址空间，多字数值与主站写入共用编码规则。
        pub(in crate::step) fn new(config: &ModbusConfig) -> Result<Self, String> {
            let slave = Self {
                unit: config.slave_id,
                tcp: config.mode == ModbusMode::Tcp,
                values: RwLock::default(),
                ports: Mutex::default(),
            };
            for row in &config.registers {
                if row.address.is_none() {
                    continue;
                }
                let value = &row.default_value;
                let raw = value.to_string();
                let text = match value.as_str().unwrap_or(&raw).trim() {
                    "" | "null" => "0",
                    other => other,
                };
                slave.update(config, row, text)?;
            }
            Ok(slave)
        }

        /// 在同一个写锁内更新所有字，保证主站读取多字数值时不会读到半个新值。
        pub(in crate::step) fn update(
            &self,
            config: &ModbusConfig,
            row: &ModbusRegisterConfig,
            text: &str,
        ) -> Result<(), String> {
            let address = row.address.ok_or("请先配置寄存器地址")?;
            address
                .checked_add(row.data_type.width() - 1)
                .ok_or("从站寄存器地址越界")?;
            let words = if row.data_type == RegisterDataType::Coil {
                vec![match text {
                    "true" | "1" => 1,
                    "false" | "0" => 0,
                    _ => return Err(format!("线圈 {address} 的值无效")),
                }]
            } else {
                config.words(row.data_type, text)?
            };
            let mut values = self.values.write().map_err(|_| "从站数据锁异常")?;
            for (offset, word) in words.into_iter().enumerate() {
                values.insert((row.function_code, address + offset as u16), word);
            }
            Ok(())
        }

        /// 已校验的下行修改共用一次写锁。
        pub(super) fn apply(&self, writes: crate::step::modbus::Writes) -> Result<(), String> {
            let mut values = self.values.write().map_err(|_| "从站数据锁异常")?;
            for ((code, start), words) in writes {
                for (offset, word) in words.into_iter().enumerate() {
                    values.insert((code, start + offset as u16), word);
                }
            }
            Ok(())
        }

        /// 按表单行号还原实时值。
        pub(in crate::step) fn snapshot(
            &self,
            config: &ModbusConfig,
        ) -> Result<HashMap<usize, String>, String> {
            let values = self.values.read().map_err(|_| "从站数据锁异常")?;
            Ok(config
                .registers
                .iter()
                .enumerate()
                .filter_map(|(index, row)| {
                    let start = row.address?;
                    let mut bytes = Vec::new();
                    for offset in 0..row.data_type.width() {
                        bytes.extend(
                            values
                                .get(&(row.function_code, start + offset))?
                                .to_be_bytes(),
                        );
                    }
                    let text = if row.data_type == RegisterDataType::Coil {
                        (bytes[1] != 0).to_string()
                    } else {
                        decode_number(config, row.data_type, &bytes)?
                    };
                    Some((index, text))
                })
                .collect())
        }

        /// 串口及 TCP 客户端按通信节点保留未收齐的请求。
        pub(in crate::step) fn receive_port(
            &self,
            source: &str,
            bytes: &[u8],
        ) -> (Vec<Vec<u8>>, bool) {
            let mut ports = self.ports.lock().unwrap();
            self.receive(ports.entry(source.to_owned()).or_default(), bytes)
        }

        /// TCP 按 MBAP 长度拆包，RTU 使用库的长度接口。0.2.0 对多写 RTU
        /// 误取数量低字节作为字节数，因此仅在此处读取帧长度，指令仍全部由库解码。
        fn frame_size(&self, data: &[u8]) -> Result<Option<usize>, ()> {
            if self.tcp {
                if data.len() < 7 {
                    return Ok(None);
                }
                let len = u16::from_be_bytes([data[4], data[5]]) as usize;
                return if (2..=254).contains(&len) {
                    Ok(Some(len + 6))
                } else {
                    Err(())
                };
            }
            if data.len() < 2 {
                return Ok(None);
            }
            match FunctionCode::new(data[1]) {
                FunctionCode::WriteMultipleCoils | FunctionCode::WriteMultipleRegisters => {
                    Ok(data.get(6).map(|n| 9 + usize::from(*n)))
                }
                _ => rtu::request_pdu_len(data)
                    .map(|n| n.map(|v| v + 3))
                    .map_err(|_| ()),
            }
        }

        /// 每条连接独立组帧，保持原请求站号和事务号。
        pub(in crate::step) fn receive(
            &self,
            buffer: &mut Vec<u8>,
            bytes: &[u8],
        ) -> (Vec<Vec<u8>>, bool) {
            buffer.extend_from_slice(bytes);
            let mut replies = Vec::new();
            let mut changed = false;
            let mut consumed = 0;
            while consumed < buffer.len() {
                let data = &buffer[consumed..];
                let len = match self.frame_size(data) {
                    Ok(Some(len)) if len <= data.len() => len,
                    Ok(_) => break,
                    Err(()) => {
                        consumed += 1;
                        continue;
                    }
                };
                let (unit, transaction_id, pdu) = if self.tcp {
                    let Ok(Some(adu)) = tcp::extract_frame(data, len - 7) else {
                        consumed += 1;
                        continue;
                    };
                    (adu.unit_id, Some(adu.transaction_id), adu.pdu)
                } else {
                    let Ok(Some(adu)) = rtu::extract_frame(data, len - 3) else {
                        consumed += 1;
                        continue;
                    };
                    (adu.slave, None, adu.pdu)
                };
                consumed += len;
                if unit != self.unit {
                    continue;
                }
                let Ok(request) = Request::try_from(pdu) else {
                    continue;
                };
                let function = FunctionCode::from(request);
                let mut payload = [0u8; 250];
                let result = self.execute(request, pdu, &mut payload);
                changed |= matches!(
                    result,
                    Ok(Response::WriteMultipleCoils(..)
                        | Response::WriteMultipleRegisters(..)
                        | Response::ReadWriteMultipleRegisters(..)
                        | Response::WriteSingleRegister(..)
                        | Response::Custom(..))
                );
                let pdu = ResponsePdu(result.map_err(|exception| ExceptionResponse {
                    function,
                    exception,
                }));
                let mut frame = vec![0; 260];
                let result = if let Some(transaction_id) = transaction_id {
                    let hdr = tcp::Header {
                        transaction_id,
                        unit_id: unit,
                    };
                    tcp::server::encode_response(tcp::ResponseAdu { hdr, pdu }, &mut frame)
                } else {
                    let hdr = rtu::Header { slave: unit };
                    rtu::server::encode_response(rtu::ResponseAdu { hdr, pdu }, &mut frame)
                };
                if let Ok(size) = result {
                    frame.truncate(size);
                    replies.push(frame);
                }
            }
            buffer.drain(..consumed);
            (replies, changed)
        }

        /// 整批验证后持锁写入，17 的读取与写入共享同一把锁。
        fn execute<'a>(
            &self,
            request: Request<'_>,
            raw: &'a [u8],
            payload: &'a mut [u8],
        ) -> Result<Response<'a>, Exception> {
            use Exception::{IllegalDataAddress, IllegalDataValue, ServerDeviceFailure};
            if request.pdu_len() != raw.len() {
                return Err(IllegalDataValue);
            }
            let (code, start, words) = match request {
                Request::WriteSingleCoil(a, bit) => (1, a, vec![u16::from(bit)]),
                Request::WriteSingleRegister(a, word) => (3, a, vec![word]),
                Request::WriteMultipleCoils(a, bits) => {
                    if !(1..=1968).contains(&bits.len()) || bits.packed_len() + 6 != raw.len() {
                        return Err(IllegalDataValue);
                    }
                    (
                        1,
                        a,
                        (0..bits.len())
                            .map(|i| u16::from(bits.get(i).unwrap()))
                            .collect(),
                    )
                }
                Request::WriteMultipleRegisters(a, data)
                | Request::ReadWriteMultipleRegisters(_, _, a, data) => {
                    let limit = if matches!(request, Request::WriteMultipleRegisters(..)) {
                        123
                    } else {
                        121
                    };
                    if !(1..=limit).contains(&data.len()) || data.payload().len() != data.len() * 2
                    {
                        return Err(IllegalDataValue);
                    }
                    (3, a, data.into_iter().collect())
                }
                _ => return self.read(request, FunctionCode::from(request), payload),
            };
            let count = words.len() as u16;
            let end = start.checked_add(count - 1).ok_or(IllegalDataAddress)?;
            let mut values = self.values.write().map_err(|_| ServerDeviceFailure)?;
            let valid = |from, to| (from..=to).all(|addr| values.contains_key(&(code, addr)));
            if !valid(start, end) {
                return Err(IllegalDataAddress);
            }
            if let Request::ReadWriteMultipleRegisters(from, n, ..) = request {
                if !(1..=125).contains(&n) {
                    return Err(IllegalDataValue);
                }
                if !valid(from, from.checked_add(n - 1).ok_or(IllegalDataAddress)?) {
                    return Err(IllegalDataAddress);
                }
            }
            for (addr, word) in (start..=end).zip(words) {
                values.insert((code, addr), word);
            }
            Ok(match request {
                // 0.2.0 的 WriteSingleCoil 响应缺少值字段，按协议回显库已校验的请求。
                Request::WriteSingleCoil(..) => {
                    Response::Custom(FunctionCode::WriteSingleCoil, &raw[1..])
                }
                Request::WriteSingleRegister(a, v) => Response::WriteSingleRegister(a, v),
                Request::WriteMultipleCoils(..) => Response::WriteMultipleCoils(start, count),
                Request::WriteMultipleRegisters(..) => {
                    Response::WriteMultipleRegisters(start, count)
                }
                Request::ReadWriteMultipleRegisters(from, n, ..) => {
                    let read: Vec<_> = (0..n).map(|i| values[&(3, from + i)]).collect();
                    let data = Data::from_words(&read, &mut payload[..read.len() * 2])
                        .map_err(|_| ServerDeviceFailure)?;
                    Response::ReadWriteMultipleRegisters(data)
                }
                _ => unreachable!(),
            })
        }

        /// 使用库的 Coils 和 Data 构造批量读取响应。
        fn read<'a>(
            &self,
            request: Request<'_>,
            function: FunctionCode,
            payload: &'a mut [u8],
        ) -> Result<Response<'a>, Exception> {
            let (start, count, limit) = match request {
                Request::ReadCoils(a, n) | Request::ReadDiscreteInputs(a, n) => (a, n, 2000),
                Request::ReadHoldingRegisters(a, n) | Request::ReadInputRegisters(a, n) => {
                    (a, n, 125)
                }
                _ => return Err(Exception::IllegalFunction),
            };
            if count == 0 || count > limit {
                return Err(Exception::IllegalDataValue);
            }
            let end = start
                .checked_add(count - 1)
                .ok_or(Exception::IllegalDataAddress)?;
            let values = self
                .values
                .read()
                .map_err(|_| Exception::ServerDeviceFailure)?;
            let words = (start..=end)
                .map(|address| {
                    values
                        .get(&(function.value(), address))
                        .copied()
                        .ok_or(Exception::IllegalDataAddress)
                })
                .collect::<Result<Vec<_>, _>>()?;
            if matches!(
                request,
                Request::ReadCoils(..) | Request::ReadDiscreteInputs(..)
            ) {
                let bits: Vec<_> = words.iter().map(|v| *v != 0).collect();
                let data = Coils::from_bools(&bits, &mut payload[..bits.len().div_ceil(8)])
                    .map_err(|_| Exception::ServerDeviceFailure)?;
                Ok(if matches!(request, Request::ReadCoils(..)) {
                    Response::ReadCoils(data)
                } else {
                    Response::ReadDiscreteInputs(data)
                })
            } else {
                let data = Data::from_words(&words, &mut payload[..words.len() * 2])
                    .map_err(|_| Exception::ServerDeviceFailure)?;
                Ok(if matches!(request, Request::ReadHoldingRegisters(..)) {
                    Response::ReadHoldingRegisters(data)
                } else {
                    Response::ReadInputRegisters(data)
                })
            }
        }
    }
}
