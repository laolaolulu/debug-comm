import { invoke } from "@tauri-apps/api/core";
import { create } from "zustand";
import { getStoreValue, setStoreValue } from "../appStore";

const WORKFLOWS_STORAGE_KEY = "workflows";
const SELECT_WORKFLOW_STORAGE_KEY = "workflow";

const createWorkflowId = () => crypto.randomUUID();

const createBlankWorkflow = (): Workflow => ({
  id: createWorkflowId(),
  name: "New Blank",
  nodes: [],
  edges: [],
});

// 工作流数据只保存普通 JSON 字段，深拷贝后可避免编辑态和已保存模板共用同一份引用。
const cloneWorkflow = (workflow: Workflow): Workflow => structuredClone(workflow);

const isDeepEqual = (a: unknown, b: unknown): boolean => {
  if (Object.is(a, b)) return true;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) {
    return false;
  }
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((item, i) => isDeepEqual(item, b[i]));
  }
  const aObj = a as Record<string, unknown>;
  const bObj = b as Record<string, unknown>;
  const aKeys = Object.keys(aObj);
  const bKeys = Object.keys(bObj);
  if (aKeys.length !== bKeys.length) return false;
  return aKeys.every((key) => Object.prototype.hasOwnProperty.call(bObj, key) && isDeepEqual(aObj[key], bObj[key]));
};

/**修改变更状态 */
export const useWorkflowIsChange = () =>
  useWorkflowStore((state) => {
    const saved = state.workflows.find(
      (workflow) => workflow.id === state.select.id,
    );
    return !saved || !isDeepEqual(saved, state.select);
  });

export interface StepManifest {
  type: string;
  data: WorkflowNodeData;
}

interface WorkflowState {
  formRevision: number;
  reset: () => void;
  steps: StepManifest[];
  /**当前选中的任务 */
  select: Workflow;
  /**切换选中的任务 */
  setSelect: (select: Workflow) => void;
  /**局部更新选中任务内某个节点的数据 */
  updateNodeData: (nodeId: string, values: Record<string, unknown>) => void;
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

  updateNodeData: (nodeId, values) => {
    set((state) => ({
      select: {
        ...state.select,
        nodes: state.select.nodes.map((item) =>
          item.id === nodeId
            ? { ...item, data: { ...item.data, ...structuredClone(values) } }
            : item,
        ),
      },
    }));
  },

  workflows: [],

  createWorkflow: (templateId) => {
    let workflow = createBlankWorkflow();
    const { workflows } = get();
    if (templateId) {
      const formwf = workflows.find((w) => w.id === templateId);
      if (formwf) {
        workflow = {
          ...cloneWorkflow(formwf),
          id: createWorkflowId(),
          name: `${formwf.name} (Copy)`,
        };
      }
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
    // 导入时只分配新任务 ID，节点参数原样保留。
    const imported = cloneWorkflow({
      ...workflow,
      id: createWorkflowId(),
    });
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
      ? stored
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
