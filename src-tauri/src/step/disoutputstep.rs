use crate::step::basestep::{BaseStep, BaseStepContext, StepManifestProvider};
use crate::step::model::{
    current_time_millis, StepManifest, StepManifestData, StepMsg, WorkflowNode,
    WorkflowStepMessagePayload,
};
use crate::step::workflow::Workflow;
use serde_json::Value;
use std::sync::{Arc, Weak};
use tauri::Emitter;

pub struct DisOutputStep {
    context: BaseStepContext,
}

impl DisOutputStep {
    /// 创建接收数据窗口步骤。
    pub fn new(node: Arc<WorkflowNode>, workflow: Weak<Workflow>) -> Result<Arc<Self>, String> {
        Ok(Arc::new(Self {
            context: BaseStepContext::new(node, workflow),
        }))
    }
}

impl BaseStep for DisOutputStep {
    /// 接收下级上行消息并推送到前端。
    fn read_down(&self, step_msg: &StepMsg<Value>) {
        let Some(app) = self.context.app() else {
            return;
        };
        let Ok(workflow) = self.context.workflow() else {
            return;
        };
        let payload = WorkflowStepMessagePayload {
            taskId: workflow.workflow.id.clone(),
            stepId: self.context.node.id.clone(),
            stepBy: step_msg.step_id.clone(),
            msg: step_msg.msg.clone(),
            time: current_time_millis(),
        };
        let _ = app.emit("workflow-step-message", payload);
    }
}

impl StepManifestProvider for DisOutputStep {
    /// 返回接收数据窗口步骤元数据。
    fn manifest() -> StepManifest {
        StepManifest {
            r#type: "DisOutputStep".into(),
            data: StepManifestData {
                name: "接收数据窗口".into(),
                description: "读取下级消息并推送给前端显示".into(),
                columns: vec![],
            },
        }
    }
}
