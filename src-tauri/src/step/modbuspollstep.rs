use super::modbus::{parse_config, ModbusConfig, ModbusMode};
use super::model::{value_to_bytes, StepMsg};
use crate::step::basestep::{BaseStep, StepManifestProvider, StepRuntime};
use crate::step::model::FORMS;
use crate::step::model::{StepManifest, StepManifestData};
use modbus_core::{rtu, tcp, Data, Request, RequestPdu};
use serde_json::Value;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use tauri::async_runtime::{self, JoinHandle};
use tauri::Emitter;
use tokio::time::{self, Duration, MissedTickBehavior};

use response::Responses;
pub struct ModbusPollStep {
    scan_interval_ms: u64,
    pub base: BaseStep,
    pub config: ModbusConfig,
    transaction: Arc<AtomicU16>,
    scan: Mutex<Option<JoinHandle<()>>>,
    responses: Arc<Mutex<Responses>>,
}

impl StepRuntime for ModbusPollStep {
    /// 初始化节点配置和独立的 TCP 事务序号。
    fn create(base: BaseStep) -> Result<Self, String> {
        let config = parse_config(&base)?;
        let scan_interval_ms = base.get_data::<u64>("scan_interval_ms")?;
        if scan_interval_ms == 0 {
            return Err(format!(
                "modbus master[{}] invalid scan_interval_ms",
                base.node.id
            ));
        }

        Ok(Self {
            base,
            config,
            scan_interval_ms,
            transaction: Arc::new(AtomicU16::new(1)),
            scan: Mutex::new(None),
            responses: Arc::default(),
        })
    }

    /// 主站每周期扫描一次，首轮留出一个周期供工作流挂载通信节点。
    fn open(&self) -> Result<(), String> {
        let mode = self.config.mode;
        let mut task = self.scan.lock().map_err(|_| "扫描任务锁异常")?;
        if task.is_some() {
            return Ok(());
        }
        let responses = Responses::new(&self.config)?;
        let requests = responses
            .batches
            .iter()
            .map(ReadBatch::request)
            .collect::<Vec<_>>();
        *self.responses.lock().unwrap() = responses;
        if requests.is_empty() {
            return Ok(());
        }
        let base = self.base.clone();
        let transaction = self.transaction.clone();
        let responses = self.responses.clone();
        let unit = self.config.slave_id;
        let period = Duration::from_millis(self.scan_interval_ms);
        *task = Some(async_runtime::spawn(async move {
            let mut timer = time::interval(period);
            timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
            timer.tick().await;
            loop {
                timer.tick().await;
                for (index, request) in requests.iter().enumerate() {
                    let Ok(frame) = Self::encode(mode, unit, &transaction, request.clone()) else {
                        continue;
                    };
                    // 先登记再发布，避免快速回包先于请求登记到达。
                    let wait = responses.lock().unwrap().track(mode, &frame, index);
                    if let Err(err) = base.write_down(&frame) {
                        eprintln!("Modbus 扫描失败：{err}");
                        continue;
                    }
                    if let Some(reply) = wait {
                        // RTU 没有事务号，同时只保留一个读取请求。
                        let _ = time::timeout(Duration::from_secs(1), reply).await;
                    }
                }
            }
        }));
        Ok(())
    }

    /// 主站从读响应更新工作台。
    fn read_down(&self, msg: &StepMsg<Value>) {
        let Ok(bytes) = value_to_bytes(&msg.msg) else {
            return;
        };
        let updates = self
            .responses
            .lock()
            .unwrap()
            .receive(&self.config, &msg.step_id, &bytes);
        if let Some(app) = &self.base.workflow.app {
            for (index, value) in updates {
                let _ = app.emit(
                    "modbus-register-value",
                    serde_json::json!({
                        "workflowId": self.base.workflow.definition.id,
                        "stepId": self.base.node.id,
                        "index": index,
                        "value": value,
                    }),
                );
            }
        }
    }

    /// 工作流关闭时终止周期读取。
    fn close(&self) {
        if let Ok(mut task) = self.scan.lock() {
            if let Some(handle) = task.take() {
                handle.abort();
            }
        }
    }
}

/// 一次读取的连续范围，成员记录原表行号及相对地址。
struct ReadBatch {
    code: u8,
    start: u16,
    count: u16,
    rows: Vec<(usize, usize)>,
}

impl ReadBatch {
    /// 按相邻起始地址分组，整条数据必须落在同一个请求内。
    fn plan(config: &ModbusConfig) -> Result<Vec<Self>, String> {
        let mut rows: Vec<_> = config
            .registers
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                Some((
                    row.function_code,
                    row.address?,
                    index,
                    row.data_type.width(),
                ))
            })
            .collect();
        rows.sort_unstable();
        let mut batches: Vec<Self> = Vec::new();
        let mut previous = 0;
        for (code, address, index, width) in rows {
            let end = address
                .checked_add(width - 1)
                .ok_or_else(|| format!("寄存器地址越界：{address}"))?;
            let limit = if code <= 2 { 2000 } else { 125 };
            if let Some(batch) = batches
                .last_mut()
                .filter(|b| b.code == code && address - previous < 10 && end - b.start < limit)
            {
                batch.count = batch.count.max(end - batch.start + 1);
                batch.rows.push((index, usize::from(address - batch.start)));
            } else {
                batches.push(Self {
                    code,
                    start: address,
                    count: width,
                    rows: vec![(index, 0)],
                });
            }
            previous = address;
        }
        Ok(batches)
    }

    /// 使用配置解析时校验过的功能码生成批量读取请求。
    fn request(&self) -> Request<'static> {
        match self.code {
            1 => Request::ReadCoils(self.start, self.count),
            2 => Request::ReadDiscreteInputs(self.start, self.count),
            3 => Request::ReadHoldingRegisters(self.start, self.count),
            4 => Request::ReadInputRegisters(self.start, self.count),
            _ => unreachable!(),
        }
    }
}

impl ModbusPollStep {
    /// 组装写请求并向下发布，返回生成的报文供工作台显示。
    pub fn write_register(&self, index: usize, text: &str) -> Result<Vec<u8>, String> {
        let unit = self.config.slave_id;
        let row = self.config.registers.get(index).ok_or("寄存器不存在")?;
        let address = row.address.ok_or("请先配置寄存器地址")?;
        let mut data = [0u8; 8];
        let request = match row.function_code {
            1 => Request::WriteSingleCoil(
                address,
                match text {
                    "1" | "true" => true,
                    "0" | "false" => false,
                    _ => return Err("线圈值只能为 0 或 1".into()),
                },
            ),
            3 => {
                let words = self.config.words(row.data_type, text)?;
                if address as usize + words.len() > 65536 {
                    return Err("寄存器地址越界".into());
                }
                if words.len() == 1 {
                    Request::WriteSingleRegister(address, words[0])
                } else {
                    // 编码器按传入切片长度计算帧长，不能包含未使用的缓冲区。
                    let payload = Data::from_words(&words, &mut data[..words.len() * 2])
                        .map_err(|e| format!("{e:?}"))?;
                    Request::WriteMultipleRegisters(address, payload)
                }
            }
            _ => return Err("该寄存器只读".into()),
        };
        let frame = Self::encode(self.config.mode, unit, &self.transaction, request)?;
        self.base.write_down(&frame)?;
        Ok(frame)
    }

    /// 定时读取和手动写入共用 TCP 事务号及下发路径。
    fn encode(
        mode: ModbusMode,
        unit: u8,
        transaction: &AtomicU16,
        request: Request<'_>,
    ) -> Result<Vec<u8>, String> {
        let pdu = RequestPdu(request);
        let mut frame = vec![0; 260];
        let len = if mode == ModbusMode::Rtu {
            let hdr = rtu::Header { slave: unit };
            rtu::client::encode_request(rtu::RequestAdu { hdr, pdu }, &mut frame)
        } else {
            let hdr = tcp::Header {
                transaction_id: transaction.fetch_add(1, Ordering::Relaxed),
                unit_id: unit,
            };
            tcp::client::encode_request(tcp::RequestAdu { hdr, pdu }, &mut frame)
        }
        .map_err(|e| format!("Modbus 编码失败：{e:?}"))?;
        frame.truncate(len);
        Ok(frame)
    }
}

impl StepManifestProvider for ModbusPollStep {
    /// 绑定独立节点类型及其编译期表单默认值。
    fn manifest() -> StepManifest {
        StepManifest {
            r#type: "ModbusPollStep".into(),
            form: include_str!("../../../src/stepForms/ModbusPollStep.jsx"),
            data: StepManifestData {
                name: "Modbus 主站".into(),
                description: "按扫描周期读取从站数据，向从站发送写入指令。".into(),
                params: FORMS["ModbusPollStep"].defaults.clone(),
            },
        }
    }
}

mod response {
    use super::ReadBatch;
    use crate::step::modbus::{decode_number, ModbusConfig, ModbusMode};
    use modbus_core::{rtu, tcp, ExceptionResponse, FunctionCode, Response};
    use std::collections::HashMap;
    use tokio::sync::oneshot;

    #[derive(Default)]
    pub(super) struct Responses {
        pub(super) batches: Vec<ReadBatch>,
        buffers: HashMap<String, Vec<u8>>,
        tcp: HashMap<u16, usize>,
        latest: HashMap<usize, u16>,
        rtu: Option<(usize, oneshot::Sender<()>)>,
    }

    impl Responses {
        pub(super) fn new(config: &ModbusConfig) -> Result<Self, String> {
            Ok(Self {
                batches: ReadBatch::plan(config)?,
                ..Self::default()
            })
        }

        /// TCP 每批只接受最新一轮的事务，RTU 用完成信号串行调度。
        pub(super) fn track(
            &mut self,
            mode: ModbusMode,
            frame: &[u8],
            index: usize,
        ) -> Option<oneshot::Receiver<()>> {
            if mode == ModbusMode::Tcp {
                let id = u16::from_be_bytes([frame[0], frame[1]]);
                if let Some(old) = self.latest.insert(index, id) {
                    self.tcp.remove(&old);
                }
                self.tcp.insert(id, index);
                None
            } else {
                let (tx, rx) = oneshot::channel();
                self.rtu = Some((index, tx));
                Some(rx)
            }
        }

        /// 分通信口缓存半帧，一次接收可以产生多行更新。
        pub(super) fn receive(
            &mut self,
            config: &ModbusConfig,
            source: &str,
            bytes: &[u8],
        ) -> Vec<(usize, String)> {
            let buffer = self.buffers.entry(source.to_owned()).or_default();
            buffer.extend_from_slice(bytes);
            let tcp = config.mode == ModbusMode::Tcp;
            let mut updates = Vec::new();
            let mut offset = 0;
            while buffer.len() - offset >= if tcp { 8 } else { 3 } {
                let data = &buffer[offset..];
                // 客户端解码器不返回消耗的字节数，先用库确定当前响应边界。
                let header = if tcp { 7 } else { 1 };
                let length = if tcp {
                    tcp::response_pdu_len(data)
                } else {
                    rtu::response_pdu_len(data)
                };
                let pdu_len = match length {
                    Ok(None) => break,
                    Ok(Some(n)) if n <= 253 => n,
                    _ => {
                        offset += 1;
                        continue;
                    }
                };
                let len = header + pdu_len + if tcp { 0 } else { 2 };
                if !tcp && data[0] != config.slave_id {
                    offset += 1;
                    continue;
                }
                if data.len() < len {
                    break;
                }
                // 0.2.0 的客户端对无法识别的 PDU 会触发 unreachable，先排除不支持的响应。
                let pdu = &data[header..header + pdu_len];
                if !matches!(pdu[0], 1..=6 | 15 | 16) && ExceptionResponse::try_from(pdu).is_err() {
                    offset += 1;
                    continue;
                }
                let (index, response) = if tcp {
                    let Ok(Some(adu)) = tcp::client::decode_response(&data[..len]) else {
                        offset += 1;
                        continue;
                    };
                    offset += len;
                    if adu.hdr.unit_id != config.slave_id {
                        continue;
                    }
                    let Some(&index) = self.tcp.get(&adu.hdr.transaction_id) else {
                        continue;
                    };
                    (index, adu.pdu.0)
                } else {
                    let Ok(Some(adu)) = rtu::client::decode_response(&data[..len]) else {
                        offset += 1;
                        continue;
                    };
                    offset += len;
                    let Some((index, _)) = &self.rtu else {
                        continue;
                    };
                    (*index, adu.pdu.0)
                };
                let batch = &self.batches[index];
                let count = usize::from(batch.count);
                match response {
                    Ok(reply) if FunctionCode::from(reply).value() == batch.code => match reply {
                        Response::ReadCoils(bits) | Response::ReadDiscreteInputs(bits)
                            if bits.packed_len() == count.div_ceil(8) =>
                        {
                            for &(row, bit) in &batch.rows {
                                if let Some(value) = bits.get(bit) {
                                    updates.push((row, value.to_string()));
                                }
                            }
                        }
                        Response::ReadHoldingRegisters(words)
                        | Response::ReadInputRegisters(words)
                            if words.payload().len() == count * 2 =>
                        {
                            for &(row, word) in &batch.rows {
                                let kind = config.registers[row].data_type;
                                let start = word * 2;
                                let end = start + usize::from(kind.width()) * 2;
                                if let Some(value) =
                                    decode_number(config, kind, &words.payload()[start..end])
                                {
                                    updates.push((row, value));
                                }
                            }
                        }
                        _ => continue,
                    },
                    Err(exception) if exception.function.value() == batch.code => {}
                    _ => continue,
                }
                if tcp {
                    if let Some(id) = self.latest.remove(&index) {
                        self.tcp.remove(&id);
                    }
                } else if let Some((_, done)) = self.rtu.take() {
                    let _ = done.send(());
                }
            }
            buffer.drain(..offset);
            updates
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::step::modbus::{Endian, RegisterDataType, WordOrder};
    use crate::step::modbusslavestep::{slave, ModbusSlaveStep};
    use crate::step::model::{WorkflowDefinition, WorkflowNode, WorkflowNodeData};
    use crate::step::workflow::Workflow;
    use std::collections::HashMap;
    use std::sync::{Arc, RwLock};

    fn test_workflow() -> Arc<Workflow> {
        Arc::new(Workflow {
            definition: WorkflowDefinition {
                id: "workflow-test".into(),
                name: "workflow-test".into(),
                description: None,
                nodes: Vec::new(),
                edges: Vec::new(),
            },
            steps: RwLock::new(HashMap::new()),
            app: None,
        })
    }

    // 模拟拖入节点后编辑指定参数。
    fn base_with_params(overrides: HashMap<String, Value>) -> BaseStep {
        let manifest = ModbusPollStep::manifest();
        let mut params = manifest.data.params;
        params.extend(overrides);
        BaseStep::new(
            Arc::new(WorkflowNode {
                id: "modbus-test".into(),
                r#type: "ModbusPollStep".into(),
                data: WorkflowNodeData {
                    name: manifest.data.name,
                    description: manifest.data.description,
                    params,
                },
            }),
            test_workflow(),
        )
    }

    fn parse_with_registers(registers: Value) -> Result<ModbusConfig, String> {
        let mut params = HashMap::new();
        params.insert("registers".into(), registers);
        parse_config(&base_with_params(params))
    }

    #[test]
    fn default_manifest_initial_values_parse() {
        let config = parse_config(&base_with_params(HashMap::new())).unwrap();

        assert_eq!(config.mode, ModbusMode::Rtu);
        assert_eq!(
            ModbusPollStep::manifest().data.params["scan_interval_ms"],
            1000
        );
        assert_eq!(config.slave_id, 1);
        assert_eq!(config.endian, Endian::BigEndian);
        assert_eq!(config.word_order, WordOrder::Normal);
        assert_eq!(config.registers.len(), 1);
        assert_eq!(config.registers[0].data_type, RegisterDataType::U16);
        assert_eq!(config.registers[0].default_value, Value::from(0));
    }

    #[test]
    fn modbus_step_new_open_and_close_are_available() {
        let manifest = ModbusPollStep::manifest();
        let step = ModbusPollStep::new(
            Arc::new(WorkflowNode {
                id: "modbus-step".into(),
                r#type: "ModbusPollStep".into(),
                data: WorkflowNodeData {
                    name: manifest.data.name,
                    description: manifest.data.description,
                    params: manifest.data.params,
                },
            }),
            test_workflow(),
        )
        .unwrap();

        step.open().unwrap();
        step.close();
        step.close();
    }

    #[test]
    fn invalid_enum_parameters_return_errors() {
        for (key, value, expected) in [
            ("mode", Value::from("other"), "invalid mode"),
            ("endian", Value::from("MiddleEndian"), "invalid endian"),
            ("word_order", Value::from("Reverse"), "invalid word_order"),
        ] {
            let mut params = HashMap::new();
            params.insert(key.into(), value);
            let err = parse_config(&base_with_params(params)).unwrap_err();
            assert!(err.contains(expected), "{err}");
        }

        let err = parse_with_registers(serde_json::json!([
            {
                "name": "bad",
                "address": 1,
                "function_code": 3,
                "data_type": "U8",
                "default_value": 0
            }
        ]))
        .unwrap_err();
        assert!(err.contains("invalid register data_type"), "{err}");
    }

    #[test]
    fn tcp_slave_replies_to_requesting_client_only() {
        use std::io::{Read, Write};
        use std::net::{TcpListener, TcpStream};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let mut workflow = test_workflow();
        let def = &mut Arc::get_mut(&mut workflow).unwrap().definition;
        def.id = "tcp-slave-loopback".into();
        let mut node = (*base_with_params(HashMap::from([
            ("mode".into(), Value::from("tcp")),
            ("slave_id".into(), Value::from(1)),
            (
                "registers".into(),
                serde_json::json!([
                    {"function_code":3,"data_type":"U16","address":0,"default_value":7},
                    {"function_code":3,"data_type":"U16","address":1,"default_value":8},
                    {"function_code":3,"data_type":"U16","address":2,"default_value":9}
                ]),
            ),
        ]))
        .node)
            .clone();
        node.r#type = "ModbusSlaveStep".into();
        node.data.params.remove("scan_interval_ms");
        def.nodes.push(node);
        def.nodes.push(serde_json::from_value(serde_json::json!({
            "id":"port","type":"TcpServerStep",
            "data":{"name":"tcp","description":"","bind_addr":"127.0.0.1","port":addr.port(),"end_flag":""}
        })).unwrap());
        def.edges.push(
            serde_json::from_value(serde_json::json!({
                "source":"modbus-test","target":"port"
            }))
            .unwrap(),
        );
        drop(listener);
        let start = workflow.run().unwrap();
        assert!(start.errors.is_empty(), "{:?}", start.errors);
        let mut a = TcpStream::connect(addr).unwrap();
        let mut b = TcpStream::connect(addr).unwrap();
        for stream in [&a, &b] {
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
        }
        let tx = AtomicU16::new(42);
        let read = |address, count| {
            ModbusPollStep::encode(
                ModbusMode::Tcp,
                1,
                &tx,
                Request::ReadHoldingRegisters(address, count),
            )
            .unwrap()
        };
        let first = read(0, 3);
        a.write_all(&first[..5]).unwrap();
        b.write_all(&read(1, 1)).unwrap();
        let mut single = [0; 11];
        b.read_exact(&mut single).unwrap();
        assert_eq!(single, [0, 43, 0, 0, 0, 5, 1, 3, 2, 0, 8]);
        a.write_all(&first[5..]).unwrap();
        let mut batch = [0; 15];
        a.read_exact(&mut batch).unwrap();
        assert_eq!(batch, [0, 42, 0, 0, 0, 9, 1, 3, 6, 0, 7, 0, 8, 0, 9]);
        let step = Workflow::running_step(&workflow.definition.id, "modbus-test").unwrap();
        let slave = (step.as_ref() as &dyn std::any::Any)
            .downcast_ref::<ModbusSlaveStep>()
            .unwrap();
        let updated = slave.slave_values(Some((1, "1234".into()))).unwrap();
        assert_eq!(updated[&1], "1234");
        assert!(slave.slave_values(Some((1, "-1".into()))).is_err());
        assert_eq!(slave.slave_values(None).unwrap()[&1], "1234");
        b.write_all(&read(1, 1)).unwrap();
        b.read_exact(&mut single).unwrap();
        assert_eq!(single, [0, 44, 0, 0, 0, 5, 1, 3, 2, 4, 210]);
        Workflow::remove(&workflow.definition.id);
    }

    #[test]
    fn slave_batch_writes_are_atomic_and_read_after_write() {
        use modbus_core::Coils;
        let mut rows: Vec<_> = (0..10)
            .map(|address| {
                serde_json::json!({
                    "function_code":1, "data_type":"Coil", "address":address
                })
            })
            .collect();
        for address in 0..3 {
            rows.push(serde_json::json!({"function_code":3,"data_type":"U16","address":address}));
        }
        let mut config = parse_with_registers(Value::Array(rows)).unwrap();
        config.slave_id = 1;
        for (mode, prefix) in [(ModbusMode::Tcp, 7), (ModbusMode::Rtu, 1)] {
            config.mode = mode;
            let slave = slave::Slave::new(&config).unwrap();
            let tx = AtomicU16::new(1);
            let exchange = |request, expected: &[u8], changed| {
                let frame = ModbusPollStep::encode(mode, 1, &tx, request).unwrap();
                let mut buffer = Vec::new();
                for byte in &frame[..frame.len() - 1] {
                    assert_eq!(slave.receive(&mut buffer, &[*byte]), (vec![], false));
                }
                let (replies, dirty) = slave.receive(&mut buffer, &frame[frame.len() - 1..]);
                assert_eq!(dirty, changed);
                assert_eq!(replies.len(), 1);
                let reply = &replies[0];
                let end = if prefix == 1 {
                    reply.len() - 2
                } else {
                    reply.len()
                };
                assert_eq!(&reply[prefix..end], expected);
                assert!(buffer.is_empty());
            };
            let mut packed = [0; 2];
            let bits = Coils::from_bools(&[true; 10], &mut packed).unwrap();
            let mut raw = [0; 4];
            let words = Data::from_words(&[123, 456], &mut raw).unwrap();
            exchange(
                Request::WriteMultipleCoils(0, bits),
                &[15, 0, 0, 0, 10],
                true,
            );
            exchange(Request::ReadCoils(0, 10), &[1, 2, 255, 3], false);
            exchange(
                Request::WriteMultipleRegisters(0, words),
                &[16, 0, 0, 0, 2],
                true,
            );
            exchange(
                Request::ReadHoldingRegisters(0, 3),
                &[3, 6, 0, 123, 1, 200, 0, 0],
                false,
            );
            exchange(Request::WriteMultipleRegisters(2, words), &[0x90, 2], false);
            exchange(
                Request::ReadWriteMultipleRegisters(2, 2, 1, words),
                &[0x97, 2],
                false,
            );
            exchange(
                Request::ReadHoldingRegisters(0, 3),
                &[3, 6, 0, 123, 1, 200, 0, 0],
                false,
            );
            exchange(
                Request::ReadWriteMultipleRegisters(0, 3, 1, words),
                &[23, 6, 0, 123, 0, 123, 1, 200],
                true,
            );
            assert_eq!(slave.snapshot(&config).unwrap()[&12], "456");
            exchange(Request::WriteSingleCoil(0, true), &[5, 0, 0, 255, 0], true);
            exchange(Request::WriteSingleRegister(0, 9), &[6, 0, 0, 0, 9], true);
        }
    }

    #[test]
    fn rtu_slave_reads_and_rejects_invalid_addresses() {
        let mut config = parse_with_registers(serde_json::json!([
            {"function_code":1,"data_type":"Coil","address":1,"default_value":true},
            {"function_code":2,"data_type":"Coil","address":1,"default_value":0},
            {"function_code":4,"data_type":"U16","address":1,"default_value":123}
        ]))
        .unwrap();
        config.mode = ModbusMode::Rtu;
        config.slave_id = 1;
        let slave = slave::Slave::new(&config).unwrap();
        slave.update(&config, &config.registers[1], "true").unwrap();
        slave.update(&config, &config.registers[2], "456").unwrap();
        let mut bytes = Vec::new();
        for (unit, req) in [
            (2, Request::ReadCoils(1, 1)),
            (1, Request::ReadCoils(1, 1)),
            (1, Request::ReadDiscreteInputs(1, 1)),
            (1, Request::ReadInputRegisters(1, 1)),
            (1, Request::ReadHoldingRegisters(10, 1)),
        ] {
            bytes.extend(
                ModbusPollStep::encode(ModbusMode::Rtu, unit, &AtomicU16::new(0), req).unwrap(),
            );
        }
        let (replies, changed) = slave.receive(&mut Vec::new(), &bytes);
        assert!(!changed);
        assert_eq!(replies.len(), 4);
        for (frame, expected) in replies.iter().zip([
            &[1, 1, 1, 1][..],
            &[1, 2, 1, 1],
            &[1, 4, 2, 1, 200],
            &[1, 0x83, 2],
        ]) {
            assert_eq!(&frame[..frame.len() - 2], expected);
            assert!(rtu::client::decode_response(frame).unwrap().is_some());
        }
    }

    #[test]
    fn tcp_split_and_reordered_replies_update_original_rows() {
        let mut config = parse_with_registers(serde_json::json!([
            {"function_code":1,"data_type":"Coil","address":0},
            {"function_code":3,"data_type":"F32","address":2}
        ]))
        .unwrap();
        config.mode = ModbusMode::Tcp;
        config.slave_id = 1;
        let mut rx = Responses::new(&config).unwrap();
        rx.track(config.mode, &[0, 1], 0);
        rx.track(config.mode, &[0, 2], 1);
        assert!(rx
            .receive(&config, "tcp", &[0, 2, 0, 0, 0, 7, 1, 3])
            .is_empty());
        assert_eq!(
            rx.receive(
                &config,
                "tcp",
                &[4, 0x41, 0x48, 0, 0, 0, 1, 0, 0, 0, 4, 1, 1, 1, 1,]
            ),
            vec![(1, "12.5".into()), (0, "true".into())]
        );
    }

    #[test]
    fn rtu_requires_valid_crc_and_ignores_write_echo() {
        let mut config = parse_with_registers(serde_json::json!([
            {"function_code":3,"data_type":"I16","address":0}
        ]))
        .unwrap();
        config.slave_id = 1;
        let mut rx = Responses::new(&config).unwrap();
        let mut signal = rx.track(config.mode, &[], 0).unwrap();
        assert!(rx
            .receive(&config, "rtu", &[1, 3, 2, 0, 7, 0, 0])
            .is_empty());
        let echo = ModbusPollStep::encode(
            config.mode,
            1,
            &AtomicU16::new(0),
            Request::WriteSingleRegister(0, 1),
        )
        .unwrap();
        assert!(rx.receive(&config, "rtu", &echo).is_empty());
        assert!(signal.try_recv().is_err());
        let mut data = vec![1, 3, 2, 0xff, 0xfe];
        data.extend(rtu::crc16(&data).to_be_bytes());
        assert_eq!(rx.receive(&config, "rtu", &data), vec![(0, "-2".into())]);
        assert!(signal.try_recv().is_ok());
    }

    #[test]
    fn batches_sort_chain_and_split_at_ten() {
        let mut config = parse_with_registers(serde_json::json!([
            {"function_code":3,"data_type":"F32","address":20},
            {"function_code":3,"data_type":"U16","address":2},
            {"function_code":3,"data_type":"I16","address":11},
            {"function_code":3,"data_type":"U16","address":30},
            {"function_code":4,"data_type":"U16","address":30}
        ]))
        .unwrap();
        config.mode = ModbusMode::Tcp;
        config.slave_id = 1;
        let mut rx = Responses::new(&config).unwrap();
        let reads: Vec<_> = rx.batches.iter().map(ReadBatch::request).collect();
        assert_eq!(
            reads,
            vec![
                Request::ReadHoldingRegisters(2, 20),
                Request::ReadHoldingRegisters(30, 1),
                Request::ReadInputRegisters(30, 1),
            ]
        );
        rx.track(config.mode, &[0, 1], 0);
        let mut frame = vec![0, 1, 0, 0, 0, 43, 1, 3, 40];
        let mut data = [0u8; 40];
        data[1] = 42;
        data[18..20].copy_from_slice(&(-3i16).to_be_bytes());
        data[36..].copy_from_slice(&12.5f32.to_be_bytes());
        frame.extend(data);
        assert_eq!(
            rx.receive(&config, "tcp", &frame),
            vec![(1, "42".into()), (2, "-3".into()), (0, "12.5".into())]
        );
    }

    #[test]
    fn batch_bits_cross_byte_boundary() {
        let mut config = parse_with_registers(serde_json::json!([
            {"function_code":2,"data_type":"Coil","address":12},
            {"function_code":2,"data_type":"Coil","address":3}
        ]))
        .unwrap();
        config.slave_id = 1;
        let mut rx = Responses::new(&config).unwrap();
        assert_eq!(rx.batches[0].request(), Request::ReadDiscreteInputs(3, 10));
        let _signal = rx.track(config.mode, &[], 0);
        let mut frame = vec![1, 2, 2, 0, 2];
        frame.extend(rtu::crc16(&frame).to_be_bytes());
        assert_eq!(
            rx.receive(&config, "rtu", &frame),
            vec![(1, "false".into()), (0, "true".into())]
        );
    }

    #[test]
    fn batches_obey_limits_without_splitting_values() {
        for (code, kind, limit) in [(1, "Coil", 2000), (3, "U16", 125)] {
            let rows: Vec<_> = (0..=limit)
                .map(|address| {
                    serde_json::json!({
                        "function_code":code, "data_type":kind, "address":address
                    })
                })
                .collect();
            let mut config = parse_with_registers(Value::Array(rows)).unwrap();
            if code == 3 {
                config.registers[limit].data_type = RegisterDataType::F64;
            }
            let batches = ReadBatch::plan(&config).unwrap();
            assert_eq!(batches.len(), 2);
            assert_eq!(batches[0].count as usize, limit);
            assert_eq!(batches[1].start as usize, limit);
            assert_eq!(batches[1].count, if code == 3 { 4 } else { 1 });
        }
    }

    #[test]
    fn scan_reads_configured_widths_and_skips_blank_addresses() {
        let config = parse_with_registers(serde_json::json!([
            {"function_code":1,"data_type":"Coil","address":0},
            {"function_code":2,"data_type":"Coil","address":1},
            {"function_code":3,"data_type":"F32","address":2},
            {"function_code":4,"data_type":"U64","address":4},
            {"function_code":3,"data_type":"U16"}
        ]))
        .unwrap();
        let reads = ReadBatch::plan(&config)
            .unwrap()
            .iter()
            .map(ReadBatch::request)
            .collect::<Vec<_>>();
        assert_eq!(
            reads,
            vec![
                Request::ReadCoils(0, 1),
                Request::ReadDiscreteInputs(1, 1),
                Request::ReadHoldingRegisters(2, 2),
                Request::ReadInputRegisters(4, 4),
            ]
        );
    }

    #[test]
    fn master_polls_until_closed_and_slave_stays_idle() {
        let step = ModbusPollStep::create(base_with_params(HashMap::from([
            ("mode".into(), Value::from("tcp")),
            ("scan_interval_ms".into(), Value::from(20)),
            (
                "registers".into(),
                serde_json::json!([
                    {"function_code":3,"data_type":"U16","address":0}
                ]),
            ),
        ])))
        .unwrap();
        step.open().unwrap();
        for _ in 0..100 {
            if step.transaction.load(Ordering::Relaxed) >= 3 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        step.close();
        let next = step.transaction.load(Ordering::Relaxed);
        assert!(next >= 3);
        let manifest = ModbusSlaveStep::manifest();
        assert!(!manifest.data.params.contains_key("scan_interval_ms"));
        let mut base = base_with_params(HashMap::new());
        let node = Arc::make_mut(&mut base.node);
        node.r#type = manifest.r#type;
        node.data.params = manifest.data.params;
        let slave = ModbusSlaveStep::create(base).unwrap();
        slave.open().unwrap();
        assert!(slave.slave_values(None).is_ok());
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(step.transaction.load(Ordering::Relaxed), next);
    }

    #[test]
    fn empty_registers_are_allowed() {
        let config = parse_with_registers(serde_json::json!([])).unwrap();

        assert!(config.registers.is_empty());
    }

    #[test]
    fn default_value_keeps_original_json_value() {
        let config = parse_with_registers(serde_json::json!([
            {
                "name": "bool",
                "address": 1,
                "function_code": 2,
                "data_type": "Coil",
                "default_value": true
            },
            {
                "name": "text",
                "address": 2,
                "function_code": 3,
                "data_type": "U16",
                "default_value": "raw"
            },
            {
                "name": "object",
                "address": 3,
                "function_code": 4,
                "data_type": "F32",
                "default_value": { "nested": 1 }
            }
        ]))
        .unwrap();

        assert_eq!(config.registers[0].default_value, Value::from(true));
        assert_eq!(config.registers[1].default_value, Value::from("raw"));
        assert_eq!(
            config.registers[2].default_value,
            serde_json::json!({ "nested": 1 })
        );
    }
}
