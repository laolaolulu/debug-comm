use crate::step::model::{MsgType, StepManifest, StepMsg, WorkflowNode};
use crate::step::workflow::Workflow;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

/// 步骤公共基类数据和能力。
#[derive(Clone)]
pub struct BaseStep {
    pub node: Arc<WorkflowNode>,
    pub workflow: Arc<Workflow>,
}

impl BaseStep {
    /// 创建步骤公共基类。
    pub fn new(node: Arc<WorkflowNode>, workflow: Arc<Workflow>) -> Self {
        Self { node, workflow }
    }

    /// 读取步骤参数。
    pub fn get_data<T>(&self, key: &str) -> Result<T, String>
    where
        T: DeserializeOwned,
    {
        let value = self
            .node
            .data
            .params
            .get(key)
            .ok_or_else(|| format!("step {} missing parameter: {key}", self.node.id))?;
        serde_json::from_value(value.clone())
            .map_err(|_| format!("step {} invalid parameter: {key}", self.node.id))
    }

    /// 读取可选步骤参数。
    pub fn get_optional_data<T>(&self, key: &str) -> Result<Option<T>, String>
    where
        T: DeserializeOwned,
    {
        self.node
            .data
            .params
            .get(key)
            .filter(|value| !value.is_null())
            .map(|value| {
                serde_json::from_value(value.clone())
                    .map_err(|_| format!("step {} invalid parameter: {key}", self.node.id))
            })
            .transpose()
    }

    /// 向下级步骤发布消息。
    pub fn write_down<T>(&self, msg: T) -> Result<usize, String>
    where
        T: Serialize,
    {
        self.workflow.publish(&self.node.id, MsgType::Down, msg)
    }

    /// 向上级步骤发布消息。
    pub fn write_up<T>(&self, msg: T) -> Result<usize, String>
    where
        T: Serialize,
    {
        self.workflow.publish(&self.node.id, MsgType::Up, msg)
    }
}

/// 所有步骤的创建、生命周期和消息能力。
pub trait StepRuntime: std::any::Any + Send + Sync {
    /// 用已创建好的公共基类构造具体步骤实例。
    fn create(base: BaseStep) -> Result<Self, String>
    where
        Self: Sized;

    /// 创建步骤实例，不启动外部资源。
    fn new(node: Arc<WorkflowNode>, workflow: Arc<Workflow>) -> Result<Arc<Self>, String>
    where
        Self: Sized + 'static,
    {
        let base = BaseStep::new(node, workflow);
        Ok(Arc::new(Self::create(base)?))
    }

    /// 启动当前步骤持有的外部资源或后台任务。
    fn open(&self) -> Result<(), String> {
        Ok(())
    }

    /// 关闭当前步骤持有的外部资源或后台任务。
    fn close(&self) {}

    /// 工作流全部可用节点已挂载，可以向上级发布初始数据。
    fn ready(&self) {}

    /// 上级消息下发到当前步骤时触发。
    fn read_up(&self, _step_msg: &StepMsg<Value>) {}

    /// 下级消息上行到当前步骤时触发。
    fn read_down(&self, _step_msg: &StepMsg<Value>) {}

    /// 多客户端通信口按连接保留半帧，应答只返回当前连接。
    fn read_connection(&self, msg: &StepMsg<Value>, _buffer: &mut Vec<u8>) -> Vec<Vec<u8>> {
        self.read_down(msg);
        Vec::new()
    }
}

/// 步骤元数据提供者。
pub trait StepManifestProvider {
    /// 返回步骤在前端可创建列表中的元数据。
    fn manifest() -> StepManifest
    where
        Self: Sized;
}
