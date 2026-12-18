use crate::step::model::FORMS;
use crate::step::basestep::{BaseStep, StepManifestProvider, StepRuntime};
use crate::step::model::{StepManifest, StepManifestData};
use modbus_core::{rtu, tcp, Data, Request, RequestPdu};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use tauri::async_runtime::{self, JoinHandle};
use tokio::time::{self, Duration, MissedTickBehavior};
use serde::Deserialize;
use serde_json::Value;
use tauri::Emitter;
use super::model::{value_to_bytes, StepMsg};
mod response;
use response::Responses;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModbusMode {
    MasterTcp,
    SlaveTcp,
    MasterRtu,
    SlaveRtu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endian {
    BigEndian,
    LittleEndian,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordOrder {
    Normal,
    Swapped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterDataType {
    Coil,
    U16,
    I16,
    U32,
    I32,
    F32,
    U64,
    I64,
    F64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModbusRegisterConfig {
    pub name: String,
    pub address: Option<u16>,
    pub function_code: u8,
    pub data_type: RegisterDataType,
    pub default_value: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModbusStepConfig {
    pub mode: ModbusMode,
    pub scan_interval_ms: u64,
    pub slave_id: u8,
    pub endian: Endian,
    pub word_order: WordOrder,
    pub registers: Vec<ModbusRegisterConfig>,
}

pub struct ModbusStep {
    pub base: BaseStep,
    pub config: ModbusStepConfig,
    transaction: Arc<AtomicU16>,
    scan: Mutex<Option<JoinHandle<()>>>,
    responses: Arc<Mutex<Responses>>,
}

impl StepRuntime for ModbusStep {
    /// 初始化节点配置和独立的 TCP 事务序号。
    fn create(base: BaseStep) -> Result<Self, String> {
        let config = parse_config(&base)?;

        Ok(Self {
            base, config,
            transaction: Arc::new(AtomicU16::new(1)),
            scan: Mutex::new(None),
            responses: Arc::default(),
        })
    }

    /// 主站每周期扫描一次，首轮留出一个周期供工作流挂载通信节点。
    fn open(&self) -> Result<(), String> {
        let mode = self.config.mode;
        if !matches!(mode, ModbusMode::MasterTcp | ModbusMode::MasterRtu) {
            return Ok(());
        }
        let mut task = self.scan.lock().map_err(|_| "扫描任务锁异常")?;
        if task.is_some() {
            return Ok(());
        }
        let responses = Responses::new(&self.config)?;
        let requests = responses.batches.iter().map(ReadBatch::request).collect::<Vec<_>>();
        *self.responses.lock().unwrap() = responses;
        if requests.is_empty() {
            return Ok(());
        }
        let base = self.base.clone();
        let transaction = self.transaction.clone();
        let responses = self.responses.clone();
        let unit = self.config.slave_id;
        let period = Duration::from_millis(self.config.scan_interval_ms);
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

    /// 将下挂通信节点返回的字节流还原成寄存器值。
    fn read_down(&self, msg: &StepMsg<Value>) {
        if !matches!(self.config.mode, ModbusMode::MasterTcp | ModbusMode::MasterRtu) {
            return;
        }
        let Ok(bytes) = value_to_bytes(&msg.msg) else { return };
        let updates = self.responses.lock().unwrap().receive(&self.config, &msg.step_id, &bytes);
        if let Some(app) = &self.base.workflow.app {
            for (index, value) in updates {
                let _ = app.emit("modbus-register-value", serde_json::json!({
                    "workflowId": self.base.workflow.definition.id,
                    "stepId": self.base.node.id,
                    "index": index,
                    "value": value,
                }));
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

impl RegisterDataType {
    fn width(self) -> u16 {
        use RegisterDataType::*;
        match self {
            Coil | U16 | I16 => 1,
            U32 | I32 | F32 => 2,
            U64 | I64 | F64 => 4,
        }
    }
}

impl ReadBatch {
    /// 按相邻起始地址分组，整条数据必须落在同一个请求内。
    fn plan(config: &ModbusStepConfig) -> Result<Vec<Self>, String> {
        let mut rows: Vec<_> = config.registers.iter().enumerate().filter_map(|(index, row)| {
            Some((row.function_code, row.address?, index, row.data_type.width()))
        }).collect();
        rows.sort_unstable();
        let mut batches: Vec<Self> = Vec::new();
        let mut previous = 0;
        for (code, address, index, width) in rows {
            let end = address.checked_add(width - 1)
                .ok_or_else(|| format!("寄存器地址越界：{address}"))?;
            let limit = if code <= 2 { 2000 } else { 125 };
            if let Some(batch) = batches.last_mut().filter(|b| {
                b.code == code && address - previous < 10 && end - b.start < limit
            }) {
                batch.count = batch.count.max(end - batch.start + 1);
                batch.rows.push((index, usize::from(address - batch.start)));
            } else {
                batches.push(Self { code, start: address, count: width, rows: vec![(index, 0)] });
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

impl ModbusStep {
    /// 组装写请求并向下发布，返回生成的报文供工作台显示。
    pub fn write_register(&self, index: usize, text: &str) -> Result<Vec<u8>, String> {
        if !matches!(self.config.mode, ModbusMode::MasterRtu | ModbusMode::MasterTcp) {
            return Err("从站不能主动发送写请求".into());
        }
        let unit = self.config.slave_id;
        let row = self.config.registers.get(index).ok_or("寄存器不存在")?;
        let address = row.address.ok_or("请先配置寄存器地址")?;
        let mut data = [0u8; 8];
        let request = match row.function_code {
            1 => Request::WriteSingleCoil(address, match text {
                "1" | "true" => true,
                "0" | "false" => false,
                _ => return Err("线圈值只能为 0 或 1".into()),
            }),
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
    fn encode(mode: ModbusMode, unit: u8, transaction: &AtomicU16,
            request: Request<'_>) -> Result<Vec<u8>, String> {
        let pdu = RequestPdu(request);
        let mut frame = vec![0; 32];
        let len = if mode == ModbusMode::MasterRtu {
            let hdr = rtu::Header { slave: unit };
            rtu::client::encode_request(rtu::RequestAdu { hdr, pdu }, &mut frame)
        } else {
            let hdr = tcp::Header {
                transaction_id: transaction.fetch_add(1, Ordering::Relaxed),
                unit_id: unit,
            };
            tcp::client::encode_request(tcp::RequestAdu { hdr, pdu }, &mut frame)
        }.map_err(|e| format!("Modbus 编码失败：{e:?}"))?;
        frame.truncate(len);
        Ok(frame)
    }
}

impl ModbusStepConfig {
    /// 按类型精确解析输入，字节序作用于每个 16 位字，字序作用于整个值。
    fn words(&self, kind: RegisterDataType, text: &str) -> Result<Vec<u16>, String> {
        use RegisterDataType::*;
        let invalid = || format!("请输入有效的 {kind:?} 数值");
        let bytes = match kind {
            U16 => text.parse::<u16>().ok().map(|v| v.to_be_bytes().to_vec()),
            I16 => text.parse::<i16>().ok().map(|v| v.to_be_bytes().to_vec()),
            U32 => text.parse::<u32>().ok().map(|v| v.to_be_bytes().to_vec()),
            I32 => text.parse::<i32>().ok().map(|v| v.to_be_bytes().to_vec()),
            U64 => text.parse::<u64>().ok().map(|v| v.to_be_bytes().to_vec()),
            I64 => text.parse::<i64>().ok().map(|v| v.to_be_bytes().to_vec()),
            F32 => text.parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v.to_be_bytes().to_vec()),
            F64 => text.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v.to_be_bytes().to_vec()),
            Coil => None,
        }.ok_or_else(invalid)?;
        let mut words: Vec<_> = bytes.chunks_exact(2).map(|pair| match self.endian {
            Endian::BigEndian => u16::from_be_bytes([pair[0], pair[1]]),
            Endian::LittleEndian => u16::from_le_bytes([pair[0], pair[1]]),
        }).collect();
        if self.word_order == WordOrder::Swapped {
            words.reverse();
        }
        Ok(words)
    }
}

impl StepManifestProvider for ModbusStep {
    /// 返回 Modbus 通信步骤的参数表单定义。
    /// 绑定节点表单和编译时提取的初始参数。
    fn manifest() -> StepManifest {
        StepManifest {
            r#type: "ModbusStep".into(),
            form: include_str!("../../../src/stepForms/ModbusStep.jsx"),
            data: StepManifestData {
                name: "Modbus 通信".into(),
                description: "配置 Modbus 主从模式、字节序、寄存器顺序和寄存器地址列表。".into(),
                params: FORMS["ModbusStep"].defaults.clone(),
            },
        }
    }
}

#[derive(Debug, Deserialize)]
struct RawModbusRegisterConfig {
    #[serde(default)]
    name: String,
    address: Option<u16>,
    function_code: u8,
    data_type: String,
    #[serde(default = "default_register_value")]
    default_value: Value,
}

fn default_register_value() -> Value {
    Value::from(0)
}

fn parse_config(base: &BaseStep) -> Result<ModbusStepConfig, String> {
    let step_id = base.node.id.as_str();
    let mode = parse_mode(&base.get_data::<String>("mode")?)
        .map_err(|err| format!("modbusstep[{step_id}] {err}"))?;
    // 主站使用目标站号，从站使用本站站号。
    let scan_interval_ms = base.get_data::<u64>("scan_interval_ms")?;
    let slave_id = base.get_data::<u8>("slave_id")?;
    if scan_interval_ms == 0 {
        return Err(format!("modbusstep[{step_id}] invalid scan_interval_ms"));
    }
    let rtu = matches!(mode, ModbusMode::MasterRtu | ModbusMode::SlaveRtu);
    if slave_id == 0 || (rtu && slave_id > 247) {
        return Err(format!("modbusstep[{step_id}] invalid slave_id: {slave_id}"));
    }
    let endian = parse_endian(&base.get_data::<String>("endian")?)
        .map_err(|err| format!("modbusstep[{step_id}] {err}"))?;
    let word_order = parse_word_order(&base.get_data::<String>("word_order")?)
        .map_err(|err| format!("modbusstep[{step_id}] {err}"))?;
    let raw_registers = base.get_data::<Vec<RawModbusRegisterConfig>>("registers")?;

    let mut registers = Vec::with_capacity(raw_registers.len());
    for (index, raw) in raw_registers.into_iter().enumerate() {
        let data_type = parse_register_data_type(&raw.data_type)
            .map_err(|err| format!("modbusstep[{step_id}] register[{index}] {err}"))?;

        // 01 和 02 共用位类型。
        let bit = data_type == RegisterDataType::Coil;
        let function_code = raw.function_code;
        if !(1..=4).contains(&function_code) || (function_code <= 2) != bit {
            return Err(format!(
                "modbusstep[{step_id}] register[{index}] invalid function_code {function_code:02} for {}",
                raw.data_type
            ));
        }
        registers.push(ModbusRegisterConfig {
            function_code,
            name: raw.name,
            address: raw.address,
            data_type,
            default_value: raw.default_value,
        });
    }

    Ok(ModbusStepConfig {
        mode,
        scan_interval_ms,
        slave_id,
        endian,
        word_order,
        registers,
    })
}

/// 模式决定角色和帧格式，不依赖下挂通信口。
fn parse_mode(value: &str) -> Result<ModbusMode, String> {
    match value {
        "master_tcp" => Ok(ModbusMode::MasterTcp),
        "slave_tcp" => Ok(ModbusMode::SlaveTcp),
        "master_rtu" => Ok(ModbusMode::MasterRtu),
        "slave_rtu" => Ok(ModbusMode::SlaveRtu),
        _ => Err(format!("invalid mode: {value}")),
    }
}

fn parse_endian(value: &str) -> Result<Endian, String> {
    match value {
        "BigEndian" => Ok(Endian::BigEndian),
        "LittleEndian" => Ok(Endian::LittleEndian),
        _ => Err(format!("invalid endian: {value}")),
    }
}

fn parse_word_order(value: &str) -> Result<WordOrder, String> {
    match value {
        "Normal" => Ok(WordOrder::Normal),
        "Swapped" => Ok(WordOrder::Swapped),
        _ => Err(format!("invalid word_order: {value}")),
    }
}

fn parse_register_data_type(value: &str) -> Result<RegisterDataType, String> {
    match value {
        "Coil" => Ok(RegisterDataType::Coil),
        "U16" => Ok(RegisterDataType::U16),
        "I16" => Ok(RegisterDataType::I16),
        "U32" => Ok(RegisterDataType::U32),
        "I32" => Ok(RegisterDataType::I32),
        "F32" => Ok(RegisterDataType::F32),
        "U64" => Ok(RegisterDataType::U64),
        "I64" => Ok(RegisterDataType::I64),
        "F64" => Ok(RegisterDataType::F64),
        _ => Err(format!("invalid register data_type: {value}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let manifest = ModbusStep::manifest();
        let mut params = manifest.data.params;
        params.extend(overrides);
        BaseStep::new(
            Arc::new(WorkflowNode {
                id: "modbus-test".into(),
                r#type: "ModbusStep".into(),
                data: WorkflowNodeData {
                    name: manifest.data.name,
                    description: manifest.data.description,
                    params,
                },
            }),
            test_workflow(),
        )
    }

    fn parse_with_registers(registers: Value) -> Result<ModbusStepConfig, String> {
        let mut params = HashMap::new();
        params.insert("registers".into(), registers);
        parse_config(&base_with_params(params))
    }

    #[test]
    fn default_manifest_initial_values_parse() {
        let config = parse_config(&base_with_params(HashMap::new())).unwrap();

        assert_eq!(config.mode, ModbusMode::MasterRtu);
        assert_eq!(config.scan_interval_ms, 1000);
        assert_eq!(config.slave_id, 1);
        assert_eq!(config.endian, Endian::BigEndian);
        assert_eq!(config.word_order, WordOrder::Normal);
        assert_eq!(config.registers.len(), 1);
        assert_eq!(config.registers[0].data_type, RegisterDataType::U16);
        assert_eq!(config.registers[0].default_value, Value::from(0));
    }

    #[test]
    fn modbus_step_new_open_and_close_are_available() {
        let manifest = ModbusStep::manifest();
        let step = ModbusStep::new(
            Arc::new(WorkflowNode {
                id: "modbus-step".into(),
                r#type: "ModbusStep".into(),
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
    fn tcp_split_and_reordered_replies_update_original_rows() {
        let mut config = parse_with_registers(serde_json::json!([
            {"function_code":1,"data_type":"Coil","address":0},
            {"function_code":3,"data_type":"F32","address":2}
        ])).unwrap();
        config.mode = ModbusMode::MasterTcp;
        config.slave_id = 1;
        let mut rx = Responses::new(&config).unwrap();
        rx.track(config.mode, &[0, 1], 0);
        rx.track(config.mode, &[0, 2], 1);
        assert!(rx.receive(&config, "tcp", &[0, 2, 0, 0, 0, 7, 1, 3]).is_empty());
        assert_eq!(rx.receive(&config, "tcp", &[
            4, 0x41, 0x48, 0, 0,
            0, 1, 0, 0, 0, 4, 1, 1, 1, 1,
        ]), vec![(1, "12.5".into()), (0, "true".into())]);
    }

    #[test]
    fn rtu_requires_valid_crc_and_ignores_write_echo() {
        let mut config = parse_with_registers(serde_json::json!([
            {"function_code":3,"data_type":"I16","address":0}
        ])).unwrap();
        config.slave_id = 1;
        let mut rx = Responses::new(&config).unwrap();
        let mut signal = rx.track(config.mode, &[], 0).unwrap();
        assert!(rx.receive(&config, "rtu", &[1, 3, 2, 0, 7, 0, 0]).is_empty());
        let echo = ModbusStep::encode(config.mode, 1, &AtomicU16::new(0),
            Request::WriteSingleRegister(0, 1)).unwrap();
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
        ])).unwrap();
        config.mode = ModbusMode::MasterTcp;
        config.slave_id = 1;
        let mut rx = Responses::new(&config).unwrap();
        let reads: Vec<_> = rx.batches.iter().map(ReadBatch::request).collect();
        assert_eq!(reads, vec![
            Request::ReadHoldingRegisters(2, 20),
            Request::ReadHoldingRegisters(30, 1),
            Request::ReadInputRegisters(30, 1),
        ]);
        rx.track(config.mode, &[0, 1], 0);
        let mut frame = vec![0, 1, 0, 0, 0, 43, 1, 3, 40];
        let mut data = [0u8; 40];
        data[1] = 42;
        data[18..20].copy_from_slice(&(-3i16).to_be_bytes());
        data[36..].copy_from_slice(&12.5f32.to_be_bytes());
        frame.extend(data);
        assert_eq!(rx.receive(&config, "tcp", &frame), vec![
            (1, "42".into()), (2, "-3".into()), (0, "12.5".into())
        ]);
    }

    #[test]
    fn batch_bits_cross_byte_boundary() {
        let mut config = parse_with_registers(serde_json::json!([
            {"function_code":2,"data_type":"Coil","address":12},
            {"function_code":2,"data_type":"Coil","address":3}
        ])).unwrap();
        config.slave_id = 1;
        let mut rx = Responses::new(&config).unwrap();
        assert_eq!(rx.batches[0].request(), Request::ReadDiscreteInputs(3, 10));
        let _signal = rx.track(config.mode, &[], 0);
        let mut frame = vec![1, 2, 2, 0, 2];
        frame.extend(rtu::crc16(&frame).to_be_bytes());
        assert_eq!(rx.receive(&config, "rtu", &frame), vec![
            (1, "false".into()), (0, "true".into())
        ]);
    }

    #[test]
    fn batches_obey_limits_without_splitting_values() {
        for (code, kind, limit) in [(1, "Coil", 2000), (3, "U16", 125)] {
            let rows: Vec<_> = (0..=limit).map(|address| serde_json::json!({
                "function_code":code, "data_type":kind, "address":address
            })).collect();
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
        ])).unwrap();
        let reads = ReadBatch::plan(&config).unwrap().iter().map(ReadBatch::request).collect::<Vec<_>>();
        assert_eq!(reads, vec![
            Request::ReadCoils(0, 1), Request::ReadDiscreteInputs(1, 1),
            Request::ReadHoldingRegisters(2, 2), Request::ReadInputRegisters(4, 4),
        ]);
    }

    #[test]
    fn master_polls_until_closed_and_slave_stays_idle() {
        let mut step = ModbusStep::create(base_with_params(HashMap::from([
            ("mode".into(), Value::from("master_tcp")),
            ("scan_interval_ms".into(), Value::from(20)),
            ("registers".into(), serde_json::json!([
                {"function_code":3,"data_type":"U16","address":0}
            ])),
        ]))).unwrap();
        step.open().unwrap();
        for _ in 0..100 {
            if step.transaction.load(Ordering::Relaxed) >= 3 { break; }
            std::thread::sleep(Duration::from_millis(10));
        }
        step.close();
        let next = step.transaction.load(Ordering::Relaxed);
        assert!(next >= 3);
        step.config.mode = ModbusMode::SlaveTcp;
        step.open().unwrap();
        assert!(step.scan.lock().unwrap().is_none());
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
