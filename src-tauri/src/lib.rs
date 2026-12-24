pub mod step;

use step::model::{StepManifest, WorkflowDefinition};
use step::workflow::{Workflow, WorkflowStartResult};
use tauri::AppHandle;

/// 中文客户端使用 GitHub 清单中的签名，从 CNB 下载同一安装包。
#[tauri::command]
async fn check_cnb_update(webview: tauri::Webview) -> Result<Option<serde_json::Value>, String> {
    use tauri::Manager;
    use tauri_plugin_updater::UpdaterExt;

    let updater = webview
        .updater_builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|err| err.to_string())?;
    let Some(mut update) = updater.check().await.map_err(|err| err.to_string())? else {
        return Ok(None);
    };
    let url = update.download_url.as_str()
        .strip_prefix("https://github.com/laolaolulu/debug-comm/releases/download/")
        .ok_or("更新包地址无效")?;
    update.download_url = format!("https://cnb.cool/laolaolulu/debug-comm/-/releases/download/{url}")
        .parse()
        .map_err(|_| "更新包地址无效")?;
    let mut metadata = serde_json::json!({
        "currentVersion": update.current_version,
        "version": update.version,
        "body": update.body,
        "rawJson": update.raw_json,
    });
    metadata["rid"] = webview.resources_table().add(update).into();
    Ok(Some(metadata))
}

/// 启动工作流。
#[tauri::command]
fn start_workflow(
    definition: WorkflowDefinition,
    app: AppHandle,
) -> Result<WorkflowStartResult, String> {
    Workflow::remove(&definition.id);
    let workflow = Workflow::new(definition, app);
    workflow.run()
}

/// 将工作台修改提交给指定的运行中 Modbus 节点。
#[tauri::command]
fn write_modbus_register(
    workflow_id: String,
    step_id: String,
    index: usize,
    target: serde_json::Value,
    value: String,
) -> Result<Vec<u8>, String> {
    let step = Workflow::running_step(&workflow_id, &step_id)
        .ok_or_else(|| format!("节点 {step_id} 未运行"))?;
    let modbus = (step.as_ref() as &dyn std::any::Any)
        .downcast_ref::<step::modbuspollstep::ModbusPollStep>()
        .ok_or_else(|| format!("节点 {step_id} 不是 Modbus 主站"))?;
    // 运行中编辑过模板时，防止同一行号指向不同地址或使用不同字序。
    let params = &modbus.base.node.data.params;
    if target["register"] != params["registers"][index]
        || ["mode", "slave_id", "endian", "word_order"].iter().any(|key| target[*key] != params[*key])
    {
        return Err(format!("节点 {step_id} 的配置已变化，请重新启动工作流"));
    }
    modbus.write_register(index, value.trim())
}

/// 读取或修改运行中的从站数据，避免设计器重排后写到错误的寄存器。
#[tauri::command]
fn modbus_slave_values(
    workflow_id: String,
    step_id: String,
    target: serde_json::Value,
    edit: Option<(usize, String)>,
) -> Result<std::collections::HashMap<usize, String>, String> {
    let step = Workflow::running_step(&workflow_id, &step_id)
        .ok_or_else(|| format!("节点 {step_id} 未运行"))?;
    let modbus = (step.as_ref() as &dyn std::any::Any)
        .downcast_ref::<step::modbusslavestep::ModbusSlaveStep>()
        .ok_or_else(|| format!("节点 {step_id} 不是 Modbus 从站"))?;
    let params = &modbus.base.node.data.params;
    if ["registers", "mode", "slave_id", "endian", "word_order"].iter().any(|key| target[*key] != params[*key]) {
        return Err(format!("节点 {step_id} 的配置已变化，请重新启动工作流"));
    }
    modbus.slave_values(edit)
}

/// 停止工作流。
#[tauri::command]
fn stop_workflow(id: &str) -> Result<(), String> {
    if Workflow::remove(id) {
        Ok(())
    } else {
        Err(format!("workflow not found: {id}"))
    }
}

/// 获取当前执行中的工作流所有 id。
#[tauri::command]
fn get_workflow_ids() -> Vec<String> {
    Workflow::list_ids()
}

/// 打开串口表单时读取当前设备列表。
#[tauri::command]
fn get_serial_ports() -> Result<Vec<String>, String> {
    serialport::available_ports()
        .map(|ports| ports.into_iter().map(|port| port.port_name).collect())
        .map_err(|err| format!("get_serial_ports failed: {err}"))
}

/// 获取所有可创建步骤。
#[tauri::command]
fn get_step_manifests() -> Vec<StepManifest> {
    Workflow::available_steps()
}

/// 启动 Tauri 应用并注册后端命令。
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            check_cnb_update,
            start_workflow,
            write_modbus_register,
            modbus_slave_values,
            stop_workflow,
            get_workflow_ids,
            get_serial_ports,
            get_step_manifests
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                for id in Workflow::list_ids() {
                    Workflow::remove(&id);
                }
            }
        });
}
