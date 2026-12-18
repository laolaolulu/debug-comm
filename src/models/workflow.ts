import { invoke } from "@tauri-apps/api/core";
import { create } from "zustand";
import { getStoreValue, setStoreValue } from "../appStore";

const WORKFLOWS_STORAGE_KEY = "workflows";
const SELECT_WORKFLOW_STORAGE_KEY = "workflow";

const createBlankWorkflow = (): Workflow => ({
  id: String(Date.now()),
  name: "New Blank",
  nodes: [],
  edges: [],
});

// 工作流数据只保存普通 JSON 字段，深拷贝后可避免编辑态和已保存模板共用同一份引用。
const cloneWorkflow = (workflow: Workflow): Workflow =>
  JSON.parse(JSON.stringify(workflow)) as Workflow;

/**修改变更状态 */
export const useWorkflowIsChange = () =>
  useWorkflowStore((state) => {
    const saved = state.workflows.find(
      (workflow) => workflow.id === state.select.id,
    );
    return !saved || JSON.stringify(saved) !== JSON.stringify(state.select);
  });

export interface StepManifest {
  type: string;
  form: string;
  data: WorkflowNodeData;
}

// 打开旧模板时丢弃旧表单，缺失字段取当前内置默认值。
const loadWorkflow = (workflow: Workflow, steps: StepManifest[]): Workflow => ({
  ...workflow,
  nodes: workflow.nodes.map(node => {
    const { columns: _columns, ...values } = node.data;
    // 旧 Modbus 模板只记录角色，补齐帧格式后再回显。
    if (node.type === "ModbusStep" && (values.mode === "master" || values.mode === "slave")) {
      values.mode += "_rtu";
    }
    const step = steps.find(item => item.type === node.type);
    return { ...node, data: { ...structuredClone(step?.data), ...values } };
  }),
});

interface WorkflowState {
  formRevision: number;
  reset: () => void;
  steps: StepManifest[];
  /**当前选中的任务 */
  select: Workflow;
  /**切换选中的任务 */
  setSelect: (select: Workflow) => void;
  /**所有任务 */
  workflows: Workflow[];

  createWorkflow: (templateId?: string | null) => void;
  importWorkflow: (workflow: Workflow) => Workflow;
  save: () => void;
  remove: (id: string) => void;
  hydrate: () => Promise<void>;
}

export const useWorkflowStore = create<WorkflowState>((set, get) => ({
  steps: [],
  formRevision: 0,
  // 恢复同一任务时重建表单，防止输入框继续显示未保存的值。
  reset: () => {
    const { workflows, select, formRevision } = get();
    const saved = workflows.find(w => w.id === select.id);
    if (saved) set({ select: cloneWorkflow(saved), formRevision: formRevision + 1 });
  },
  select: createBlankWorkflow(),
  setSelect: (select) => {
    const selectedId = get().select.id;
    set({ select: cloneWorkflow(select) });
    if (select.id !== selectedId) {
      void setStoreValue(SELECT_WORKFLOW_STORAGE_KEY, select.id);
    }
  },

  workflows: [],

  createWorkflow: (templateId) => {
    let workflow = createBlankWorkflow();
    const { workflows } = get();
    if (templateId) {
      const formwf = workflows.find((w) => w.id === templateId)!;
      workflow = {
        ...formwf,
        id: String(Date.now()),
        name: `${formwf.name} (Copy)`,
      };
    }
    const next = [...workflows, workflow];
    set({
      select: workflow,
      workflows: next,
    });
    void setStoreValue(WORKFLOWS_STORAGE_KEY, next);
    void setStoreValue(SELECT_WORKFLOW_STORAGE_KEY, workflow.id);
  },

  importWorkflow: (workflow) => {
    const imported = loadWorkflow({
      ...workflow,
      id: String(Date.now()),
    }, get().steps);
    const { workflows } = get();
    const next = [...workflows, imported];

    set({
      select: imported,
      workflows: next,
    });
    void setStoreValue(WORKFLOWS_STORAGE_KEY, next);
    void setStoreValue(SELECT_WORKFLOW_STORAGE_KEY, imported.id);

    return imported;
  },

  save: () => {
    const { select, workflows } = get();
    const saved = cloneWorkflow(select);
    const idx = workflows.findIndex((w) => w.id === select.id);
    const next =
      idx >= 0
        ? workflows.map((w) => (w.id === select.id ? saved : w))
        : [...workflows, saved];
    set({ workflows: next });
    void setStoreValue(WORKFLOWS_STORAGE_KEY, next);
  },

  remove: (id) => {
    const { workflows } = get();
    const kept = workflows.filter((w) => w.id !== id);
    const next = kept.length > 0 ? kept : [createBlankWorkflow()];
    const select = next[0];
    set({
      select: cloneWorkflow(select),
      workflows: next,
    });
    void setStoreValue(WORKFLOWS_STORAGE_KEY, next);
    void setStoreValue(SELECT_WORKFLOW_STORAGE_KEY, select.id);
  },

  hydrate: async () => {
    const stored = await getStoreValue<Workflow[]>(WORKFLOWS_STORAGE_KEY, []);
    const steps = await invoke<StepManifest[]>("get_step_manifests").catch(() => []);
    const workflows = stored.length > 0
      ? stored.map(workflow => loadWorkflow(workflow, steps))
      : [createBlankWorkflow()];
    const selectedId = await getStoreValue<string | undefined>(
      SELECT_WORKFLOW_STORAGE_KEY,
      undefined,
    );
    const select = workflows.find((w) => w.id === selectedId) ?? workflows[0];

    set({
      steps,
      select: cloneWorkflow(select),
      workflows,
    });

    if (stored.length === 0) {
      void setStoreValue(WORKFLOWS_STORAGE_KEY, workflows);
    }
    void setStoreValue(SELECT_WORKFLOW_STORAGE_KEY, select.id);
  },
}));

void useWorkflowStore.getState().hydrate();
