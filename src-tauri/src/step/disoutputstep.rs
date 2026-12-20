use crate::step::model::FORMS;
use crate::step::basestep::{BaseStep, StepManifestProvider, StepRuntime};
use crate::step::model::{
    current_time_millis, StepManifest, StepManifestData, StepMsg, WorkflowStepMessagePayload,
};
use serde_json::Value;
use tauri::Emitter;

pub struct DisOutputStep {
    base: BaseStep,
}

impl StepRuntime for DisOutputStep {
    /// 创建接收数据窗口步骤。
    fn create(base: BaseStep) -> Result<Self, String> {
        Ok(Self { base })
    }

    /// 接收下级上行消息并推送到前端。
    fn read_down(&self, step_msg: &StepMsg<Value>) {
        let Some(app) = self.base.workflow.app.clone() else {
            return;
        };
        let payload = WorkflowStepMessagePayload {
        monitor: step_msg.monitor.as_ref(),
            taskId: &self.base.workflow.definition.id,
            stepId: &self.base.node.id,
            stepBy: &step_msg.step_id,
            msg: &step_msg.msg,
            time: current_time_millis(),
        };
        let _ = app.emit("workflow-step-message", payload);
    }
}

impl StepManifestProvider for DisOutputStep {
    /// 返回接收数据窗口步骤元数据。
    /// 绑定节点表单和编译时提取的初始参数。
    fn manifest() -> StepManifest {
        StepManifest {
            r#type: "DisOutputStep".into(),
            form: include_str!("../../../src/stepForms/DisOutputStep.jsx"),
            data: StepManifestData {
                name: "接收数据窗口".into(),
                description: "读取下级消息并推送给前端显示".into(),
                params: FORMS["DisOutputStep"].defaults.clone(),
            },
        }
    }
}
