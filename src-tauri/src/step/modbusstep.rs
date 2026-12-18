use crate::step::model::FORMS;
use crate::step::basestep::{BaseStep, StepManifestProvider, StepRuntime};
use crate::step::model::{StepManifest, StepManifestData};
use serde::Deserialize;
use serde_json::Value;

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
    pub address: u16,
    pub function_code: u8,
    pub data_type: RegisterDataType,
    pub default_value: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModbusStepConfig {
    pub mode: ModbusMode,
    pub scan_interval_ms: u64,
    pub endian: Endian,
    pub word_order: WordOrder,
    pub registers: Vec<ModbusRegisterConfig>,
}

pub struct ModbusStep {
    pub base: BaseStep,
    pub config: ModbusStepConfig,
}

impl StepRuntime for ModbusStep {
    /// 创建 Modbus 参数步骤，当前仅解析配置，不执行实际通信。
    fn create(base: BaseStep) -> Result<Self, String> {
        let config = parse_config(&base)?;

        Ok(Self { base, config })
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
    // 表单留空时保持原有的运行时默认地址。
    #[serde(default)]
    address: u16,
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
        scan_interval_ms: base.get_data::<u64>("scan_interval_ms")?,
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
