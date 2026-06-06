use crate::step::basestep::{BaseStep, BaseStepContext, StepManifestProvider};
use crate::step::model::{StepManifest, StepManifestData, WorkflowNode};
use crate::step::workflow::Workflow;
use std::sync::{Arc, Weak};

pub struct ModbusStep {
    _context: BaseStepContext,
}

impl ModbusStep {
    /// 创建 Modbus 参数步骤，当前仅保存配置，不执行实际通信。
    pub fn new(node: Arc<WorkflowNode>, workflow: Weak<Workflow>) -> Result<Arc<Self>, String> {
        Ok(Arc::new(Self {
            _context: BaseStepContext::new(node, workflow),
        }))
    }
}

impl BaseStep for ModbusStep {}

impl StepManifestProvider for ModbusStep {
    /// 返回 Modbus 通信步骤的参数表单定义。
    fn manifest() -> StepManifest {
        StepManifest {
            r#type: "ModbusStep".into(),
            data: StepManifestData {
                name: "Modbus 通信".into(),
                description: "配置 Modbus 主从模式、字节序、寄存器顺序和寄存器地址列表。".into(),
                columns: vec![
                    serde_json::json!({
                        "title": "模式",
                        "dataIndex": "mode",
                        "valueType": "select",
                        "initialValue": "master",
                        "valueEnum": {
                            "master": { "text": "主站" },
                            "slave": { "text": "从站" }
                        }
                    }),
                    serde_json::json!({
                        "title": "扫描周期(ms)",
                        "dataIndex": "scan_interval_ms",
                        "valueType": "digit",
                        "initialValue": 1000
                    }),
                    serde_json::json!({
                        "title": "Endian",
                        "dataIndex": "endian",
                        "valueType": "select",
                        "initialValue": "BigEndian",
                        "valueEnum": {
                            "BigEndian": { "text": "BigEndian" },
                            "LittleEndian": { "text": "LittleEndian" }
                        }
                    }),
                    serde_json::json!({
                        "title": "WordOrder",
                        "dataIndex": "word_order",
                        "valueType": "select",
                        "initialValue": "Normal",
                        "valueEnum": {
                            "Normal": { "text": "Normal" },
                            "Swapped": { "text": "Swapped" }
                        }
                    }),
                    serde_json::json!({
                        "title": "寄存器地址列表",
                        "dataIndex": "registers",
                        "valueType": "formList",
                        "initialValue": [
                            {
                                "name": "",
                                "address": 0,
                                "data_type": "U16",
                                "default_value": 0
                            }
                        ],
                        "creatorButtonProps": {
                            "creatorButtonText": "添加寄存器"
                        },
                        "columns": [
                            {
                                "title": "名称",
                                "dataIndex": "name",
                                "valueType": "text",
                                "initialValue": ""
                            },
                            {
                                "title": "寄存器地址",
                                "dataIndex": "address",
                                "valueType": "digit",
                                "initialValue": 0
                            },
                            {
                                "title": "寄存器类型",
                                "dataIndex": "data_type",
                                "valueType": "select",
                                "initialValue": "U16",
                                "valueEnum": {
                                    "Coil": { "text": "Coil" },
                                    "U16": { "text": "U16" },
                                    "I16": { "text": "I16" },
                                    "U32": { "text": "U32" },
                                    "I32": { "text": "I32" },
                                    "F32": { "text": "F32" },
                                    "U64": { "text": "U64" },
                                    "I64": { "text": "I64" },
                                    "F64": { "text": "F64" }
                                }
                            },
                            {
                                "title": "默认值",
                                "dataIndex": "default_value",
                                "valueType": "digit",
                                "initialValue": 0
                            }
                        ]
                    }),
                ],
            },
        }
    }
}
