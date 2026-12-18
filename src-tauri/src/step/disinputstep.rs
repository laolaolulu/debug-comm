use crate::step::model::form_spec;
use crate::step::basestep::{BaseStep, StepManifestProvider, StepRuntime};
use crate::step::model::{value_to_bytes, StepManifest, StepManifestData};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Mutex;
use tauri::{EventId, Listener};

#[derive(Debug, Deserialize)]
struct DisInputStepPayload {
    #[serde(rename = "stepId")]
    step_id: String,
    msg: Value,
}

pub struct DisInputStep {
    base: BaseStep,
    event_id: Mutex<Option<EventId>>,
}

impl StepRuntime for DisInputStep {
    /// 创建发送窗口步骤，前端事件监听在 open 时注册。
    fn create(base: BaseStep) -> Result<Self, String> {
        Ok(Self {
            base,
            event_id: Mutex::new(None),
        })
    }

    /// 监听前端发送事件，并按 step id 向下发布消息。
    fn open(&self) -> Result<(), String> {
        let Ok(mut current_event_id) = self.event_id.lock() else {
            return Ok(());
        };
        if current_event_id.is_some() {
            return Ok(());
        }

        let Some(app) = self.base.workflow.app.clone() else {
            return Ok(());
        };
        let step_id = self.base.node.id.clone();
        let base = self.base.clone();
        let event_id = app.listen("workflow-step-input-message", move |event| {
            let Ok(payload) = serde_json::from_str::<DisInputStepPayload>(event.payload()) else {
                return;
            };
            if payload.step_id != step_id {
                return;
            };
            let Ok(bytes) = value_to_bytes(&payload.msg) else {
                return;
            };
            let _ = base.write_down(bytes);
        });
        *current_event_id = Some(event_id);
        Ok(())
    }

    /// 释放前端事件监听。
    fn close(&self) {
        let Ok(mut current_event_id) = self.event_id.lock() else {
            return;
        };
        if let (Some(app), Some(event_id)) =
            (self.base.workflow.app.clone(), current_event_id.take())
        {
            app.unlisten(event_id);
        }
    }
}

impl Drop for DisInputStep {
    fn drop(&mut self) {
        self.close();
    }
}

impl StepManifestProvider for DisInputStep {
    /// 返回发送数据窗口步骤元数据。
    /// 绑定节点表单和编译时提取的初始参数。
    fn manifest() -> StepManifest {
        StepManifest {
            r#type: "DisInputStep".into(),
            form: include_str!("../../../src/stepForms/DisInputStep.jsx"),
            data: StepManifestData {
                name: "发送数据窗口".into(),
                description: "接收前端发送事件，按 step id 向下发布消息".into(),
                params: form_spec("DisInputStep").defaults.clone(),
            },
        }
    }
}
