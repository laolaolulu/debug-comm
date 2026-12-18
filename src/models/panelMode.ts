import { create } from "zustand";
import { getStoreValue, setStoreValue } from "../appStore";

export type PanelMode = "utf-8" | "hex";
type Modes = Record<string, PanelMode>;
const storageKey = "panelModes";
const useModes = create<{ modes?: Modes }>(() => ({}));

void getStoreValue<Modes>(storageKey, {}).then(modes => useModes.setState({ modes }));

// 按工作流和节点分别记住收发格式，加载完成前不接受输入。
export function usePanelMode(workflowId: string, nodeId: string) {
  const key = JSON.stringify([workflowId, nodeId]);
  const mode = useModes(state => state.modes && (state.modes[key] === "hex" ? "hex" : "utf-8"));
  const setMode = (next: PanelMode) => {
    const modes = { ...useModes.getState().modes, [key]: next };
    useModes.setState({ modes });
    void setStoreValue(storageKey, modes);
  };
  return [mode, setMode] as const;
}
