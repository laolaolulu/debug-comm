use crate::step::basestep::{BaseStep, BaseStepContext, StepManifestProvider};
use crate::step::model::{value_to_bytes, StepManifest, StepManifestData, WorkflowNode};
use crate::step::workflow::Workflow;
use serde::Deserialize;
use serde_json::Value;
use std::sync::{Arc, Weak};
use tauri::{EventId, Listener};

#[derive(Debug, Deserialize)]
struct DisInputStepPayload {
    #[serde(rename = "stepId")]
    step_id: String,
    msg: Value,
}

pub struct DisInputStep {
    context: BaseStepContext,
    event_id: Option<EventId>,
}

impl DisInputStep {
    /// 创建发送窗口步骤并监听前端发送事件。
    pub fn new(node: Arc<WorkflowNode>, workflow: Weak<Workflow>) -> Result<Arc<Self>, String> {
        let step_id = node.id.clone();
        let context = BaseStepContext::new(node, workflow);
        let event_id = context.app().map(|app| {
            let context = context.clone();
            app.listen("workflow-step-input-message", move |event| {
                let Ok(payload) = serde_json::from_str::<DisInputStepPayload>(event.payload())
                else {
                    return;
                };
                if payload.step_id != step_id {
                    return;
                };
                let Ok(bytes) = value_to_bytes(&payload.msg) else {
                    return;
                };
                let _ = context.write_down(bytes);
            })
        });

        Ok(Arc::new(Self { context, event_id }))
    }
}

impl BaseStep for DisInputStep {}

impl Drop for DisInputStep {
    /// 释放前端事件监听。
    fn drop(&mut self) {
        if let (Some(app), Some(event_id)) = (self.context.app(), self.event_id.take()) {
            app.unlisten(event_id);
        }
    }
}

impl StepManifestProvider for DisInputStep {
    /// 返回发送数据窗口步骤元数据。
    fn manifest() -> StepManifest {
        StepManifest {
            r#type: "DisInputStep".into(),
            data: StepManifestData {
                name: "发送数据窗口".into(),
                description: "接收前端发送事件，按 step id 向下发布消息".into(),
                columns: vec![],
            },
        }
    }
}
