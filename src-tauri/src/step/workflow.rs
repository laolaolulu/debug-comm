#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
use super::serialsdk::{VirtualSerialPortStep, SerialMonitorStep};
use crate::step::basestep::{StepManifestProvider, StepRuntime};
use crate::step::disinputstep::DisInputStep;
use crate::step::disoutputstep::DisOutputStep;
use crate::step::javascriptstep::JavaScriptStep;
use crate::step::modbuspollstep::ModbusPollStep;
use crate::step::modbusslavestep::ModbusSlaveStep;
use crate::step::model::{MsgType, StepManifest, StepMsg, WorkflowDefinition, WorkflowNode};
use crate::step::serialportstep::SerialPortStep;
use crate::step::tcpclientstep::TcpClientStep;
use crate::step::tcpserverstep::TcpServerStep;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, OnceLock, RwLock};
use tauri::AppHandle;

type WorkflowRegistry = RwLock<HashMap<String, Arc<Workflow>>>;

static WORKFLOW_INSTANCES: OnceLock<WorkflowRegistry> = OnceLock::new();

/// 获取全局运行中工作流注册表。
fn workflow_instances() -> &'static WorkflowRegistry {
    WORKFLOW_INSTANCES.get_or_init(|| RwLock::new(HashMap::new()))
}
pub struct Workflow {
    pub definition: WorkflowDefinition,
    pub steps: RwLock<HashMap<String, Arc<dyn StepRuntime>>>,
    pub app: Option<AppHandle>,
}

#[derive(Debug, Serialize)]
pub struct WorkflowStartError {
    #[serde(rename = "stepId")]
    pub step_id: String,
    #[serde(rename = "stepName")]
    pub step_name: String,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct WorkflowStartResult {
    pub started: bool,
    #[serde(rename = "serialDriverRestartRequired")]
    pub serial_driver_restart_required: bool,
    pub errors: Vec<WorkflowStartError>,
}

impl Workflow {
    /// 返回当前后端支持的所有步骤类型定义。
    pub fn available_steps() -> Vec<StepManifest> {
        vec![
            DisInputStep::manifest(),
            DisOutputStep::manifest(),
            TcpClientStep::manifest(),
            TcpServerStep::manifest(),
            SerialPortStep::manifest(),
            #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
            VirtualSerialPortStep::manifest(),
            #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
            SerialMonitorStep::manifest(),
            super::mqtt::manifest(false),
            super::mqtt::manifest(true),
            ModbusPollStep::manifest(),
            ModbusSlaveStep::manifest(),
            JavaScriptStep::manifest(),
        ]
    }

    /// 创建带 Tauri 应用句柄的工作流实例。
    pub fn new(definition: WorkflowDefinition, app: AppHandle) -> Arc<Self> {
        Arc::new(Self {
            definition,
            steps: RwLock::new(HashMap::new()),
            app: Some(app),
        })
    }

    /// 按拓扑顺序实例化并启动工作流中的所有步骤。
    pub fn run(self: &Arc<Self>) -> Result<WorkflowStartResult, String> {
        self.shutdown();

        let mut sorted_nodes = self.sort_node_indices();
        // Local brokers must listen before clients connect.
        sorted_nodes.sort_by_key(|&i| self.definition.nodes[i].r#type != "MqttServerStep");
        let mut steps = HashMap::<String, Arc<dyn StepRuntime>>::new();
        let mut errors = Vec::<WorkflowStartError>::new();

        // 所有必填项通过后再打开设备，避免部分节点提前启动。
        for node in &self.definition.nodes {
            let Some(form) = super::model::FORMS.get(&node.r#type) else {
                errors.push(WorkflowStartError {
                    step_id: node.id.clone(),
                    step_name: node.data.name.clone(),
                    message: format!("未找到节点表单：{}", node.r#type),
                });
                continue;
            };
            for key in &form.required {
                let missing = match node.data.params.get(key) {
                    None | Some(Value::Null) => true,
                    Some(Value::String(s)) => s.trim().is_empty(),
                    Some(Value::Array(a)) => a.is_empty(),
                    _ => false,
                };
                if missing {
                    errors.push(WorkflowStartError {
                        step_id: node.id.clone(),
                        step_name: node.data.name.clone(),
                        message: format!("节点「{}」缺少必填参数 {key}，请先配置", node.data.name),
                    });
                }
            }
        }
        if !errors.is_empty() {
            return Ok(WorkflowStartResult { started: false, errors, serial_driver_restart_required: false });
        }

        // Share one installation attempt and its outcome across all serial SDK nodes.
        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        let sdk = std::cell::OnceCell::new();
        for node_index in sorted_nodes {
            let node = Arc::new(self.definition.nodes[node_index].clone());
            match self.instantiate_step(Arc::clone(&node)) {
                Ok(step) => {
                    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
                    if matches!(node.r#type.as_str(), "VirtualSerialPortStep" | "SerialMonitorStep") {
                        if let Err(message) = sdk.get_or_init(super::serialsdk::session) {
                            errors.push(WorkflowStartError {
                                step_id: node.id.clone(),
                                step_name: node.data.name.clone(),
                                message: message.clone(),
                            });
                            continue;
                        }
                    }
                    if let Err(message) = step.open() {
                        step.close();
                        errors.push(WorkflowStartError {
                            step_id: node.id.clone(),
                            step_name: node.data.name.clone(),
                            message,
                        });
                    } else {
                        steps.insert(node.id.clone(), step);
                    }
                }
                Err(message) => {
                    errors.push(WorkflowStartError {
                        step_id: node.id.clone(),
                        step_name: node.data.name.clone(),
                        message,
                    });
                }
            }
        }

        let started = !steps.is_empty();
        if let Ok(mut current_steps) = self.steps.write() {
            current_steps.clear();
            current_steps.extend(steps);
        }
        if started {
            self.register_running();
            // 发布期间需要再次查找相邻节点，先释放步骤表读锁。
            let ready = self.steps.read().map_err(|_| "工作流节点锁异常")?
                .values().cloned().collect::<Vec<_>>();
            for step in ready {
                step.ready();
            }
        }

        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        let serial_driver_restart_required = matches!(sdk.get(), Some(Ok(s)) if s.restart_required());
        #[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
        let serial_driver_restart_required = false;
        Ok(WorkflowStartResult { started, errors, serial_driver_restart_required })
    }

    /// 清空当前步骤实例，让后台任务和连接随步骤释放。
    pub fn shutdown(&self) {
        // Readers may be publishing while close waits for cancellation.
        let Ok(mut steps) = self.steps.write() else { return };
        let detached = std::mem::take(&mut *steps);
        drop(steps);
        for step in detached.values() {
            step.close();
        }
    }

    /// 将步骤消息按方向转发给相邻步骤。
    pub fn publish<T>(&self, step_id: &str, action: MsgType, msg: T) -> Result<usize, String>
    where
        T: Serialize,
    {
        self.publish_with_monitor(step_id, action, msg, None)
    }

    pub(super) fn publish_with_monitor<T: Serialize>(
        &self, step_id: &str, action: MsgType, msg: T, monitor: Option<Value>,
    ) -> Result<usize, String> {
        let step_msg = StepMsg {
            monitor,
            step_id: step_id.to_owned(),
            action,
            to_step: None,
            msg: serde_json::to_value(msg).map_err(|err| err.to_string())?,
        };

        let targets = self.message_targets(&step_msg);
        let count = targets.len();

        for (target_id, target) in targets {
            let mut target_msg = step_msg.clone();
            target_msg.to_step = Some(target_id);
            match target_msg.action {
                MsgType::Down => target.read_up(&target_msg),
                MsgType::Up => target.read_down(&target_msg),
            }
        }

        Ok(count)
    }

    /// 按工作流和节点定位运行中的实例，释放读锁后再向下发送。
    pub fn running_step(id: &str, step_id: &str) -> Option<Arc<dyn StepRuntime>> {
        let workflow = workflow_instances().read().ok()?.get(id)?.clone();
        let steps = workflow.steps.read().ok()?;
        steps.get(step_id).cloned()
    }

    /// 获取当前全局注册表中的全部工作流 id。
    pub fn list_ids() -> Vec<String> {
        workflow_instances()
            .read()
            .map(|registry| registry.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// 按 id 从全局注册表移除工作流并关闭其步骤。
    pub fn remove(id: &str) -> bool {
        let removed = workflow_instances()
            .write()
            .ok()
            .and_then(|mut registry| registry.remove(id));
        let existed = removed.is_some();
        if let Some(workflow) = removed.as_ref() {
            workflow.shutdown();
        }
        drop(removed);
        existed
    }

    /// 将运行中的工作流注册到全局集合。
    fn register_running(self: &Arc<Self>) {
        if let Ok(mut registry) = workflow_instances().write() {
            registry.insert(self.definition.id.clone(), Arc::clone(self));
        }
    }

    /// 按节点类型创建具体步骤实例。
    fn instantiate_step(
        self: &Arc<Self>,
        node: Arc<WorkflowNode>,
    ) -> Result<Arc<dyn StepRuntime>, String> {
        let workflow = Arc::clone(self);
        match node.r#type.as_str() {
            "DisInputStep" => {
                let step: Arc<dyn StepRuntime> = DisInputStep::new(node, workflow)?;
                Ok(step)
            }
            "DisOutputStep" => {
                let step: Arc<dyn StepRuntime> = DisOutputStep::new(node, workflow)?;
                Ok(step)
            }
            #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
            "VirtualSerialPortStep" => Ok(VirtualSerialPortStep::new(node, workflow)?),
            #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
            "SerialMonitorStep" => Ok(SerialMonitorStep::new(node, workflow)?),
            "SerialPortStep" => {
                let step: Arc<dyn StepRuntime> = SerialPortStep::new(node, workflow)?;
                Ok(step)
            }
            "TcpClientStep" => {
                let step: Arc<dyn StepRuntime> = TcpClientStep::new(node, workflow)?;
                Ok(step)
            }
            "TcpServerStep" => {
                let step: Arc<dyn StepRuntime> = TcpServerStep::new(node, workflow)?;
                Ok(step)
            }
            "MqttClientStep" | "MqttServerStep" => Ok(super::mqtt::MqttStep::new(node, workflow)?),
            "ModbusPollStep" => Ok(ModbusPollStep::new(node, workflow)?),
            "ModbusSlaveStep" => Ok(ModbusSlaveStep::new(node, workflow)?),
            "JavaScriptStep" => {
                let step: Arc<dyn StepRuntime> = JavaScriptStep::new(node, workflow)?;
                Ok(step)
            }
            _ => Err(format!("unsupported step type: {}", node.r#type)),
        }
    }

    /// 按 edges 拓扑顺序排列节点，异常残留节点按原顺序补齐。
    fn sort_node_indices(&self) -> Vec<usize> {
        let node_count = self.definition.nodes.len();
        // node id -> index 的查找表（借用 id，不 clone）
        let id_to_index: HashMap<&str, usize> = self
            .definition
            .nodes
            .iter()
            .enumerate()
            .map(|(index, node)| (node.id.as_str(), index))
            .collect();

        let mut indegree = vec![0_usize; node_count];
        let mut graph: Vec<Vec<usize>> = vec![Vec::new(); node_count];

        for edge in self.definition.edges.iter() {
            if let (Some(&src), Some(&dst)) = (
                id_to_index.get(edge.source.as_str()),
                id_to_index.get(edge.target.as_str()),
            ) {
                graph[src].push(dst);
                indegree[dst] += 1;
            }
        }

        let mut queue: VecDeque<usize> = (0..node_count).filter(|&i| indegree[i] == 0).collect();
        // 保证稳定性：排序初始零入度节点
        let mut initial: Vec<usize> = queue.drain(..).collect();
        initial.sort();
        queue.extend(initial);

        let mut sorted = Vec::with_capacity(node_count);
        let mut visited = vec![false; node_count];

        while let Some(node_index) = queue.pop_front() {
            if visited[node_index] {
                continue;
            }
            visited[node_index] = true;
            sorted.push(node_index);

            for &target in &graph[node_index] {
                indegree[target] -= 1;
                if indegree[target] == 0 {
                    queue.push_back(target);
                }
            }
        }

        // 残留节点（环或孤立节点）按原序补齐
        for (i, &v) in visited.iter().enumerate() {
            if !v {
                sorted.push(i);
            }
        }

        sorted
    }

    /// 每个连接独立分发数据，接收窗口仍能看到同一份原始消息。
    pub(super) fn receive_client(
        &self, source: &str, bytes: &[u8], buffers: &mut HashMap<String, Vec<u8>>,
    ) -> Result<Vec<Vec<u8>>, String> {
        let mut msg = StepMsg {
            monitor: None,
            step_id: source.to_owned(),
            action: MsgType::Up,
            to_step: None,
            msg: serde_json::to_value(bytes).map_err(|err| err.to_string())?,
        };
        let mut replies = Vec::new();
        for (id, target) in self.message_targets(&msg) {
            msg.to_step = Some(id.clone());
            replies.extend(target.read_connection(&msg, buffers.entry(id).or_default()));
        }
        Ok(replies)
    }

    /// 根据消息方向找到需要触发的相邻步骤。
    fn message_targets(&self, step_msg: &StepMsg<Value>) -> Vec<(String, Arc<dyn StepRuntime>)> {
        let Ok(steps) = self.steps.read() else {
            return Vec::new();
        };

        self.definition
            .edges
            .iter()
            .filter_map(|edge| match step_msg.action {
                MsgType::Down if edge.source == step_msg.step_id => steps
                    .get(&edge.target)
                    .map(|step| (edge.target.clone(), Arc::clone(step))),
                MsgType::Up if edge.target == step_msg.step_id => steps
                    .get(&edge.source)
                    .map(|step| (edge.source.clone(), Arc::clone(step))),
                _ => None,
            })
            .collect()
    }
}

impl Drop for Workflow {
    /// 工作流释放时从全局注册表注销自己。
    fn drop(&mut self) {
        Self::remove(&self.definition.id);
    }
}
