import { create } from "zustand";
import { getStoreValue, setStoreValue } from "../appStore";

type Layout = Record<string, (number | string)[]>;
const storageKey = "panelLayout";
const useLayout = create<{ sizes?: Layout }>(() => ({}));

// 在 Splitter 首次挂载前恢复尺寸，defaultSize 只在初始化时读取。
void getStoreValue<Layout>(storageKey, {}).then(sizes => useLayout.setState({ sizes }));

// 设计器保留侧栏像素宽度，工作台按比例适配不同窗口大小。
export function usePanelLayout(key: string) {
  const sizes = useLayout(state => state.sizes?.[key]);
  const ready = useLayout(state => state.sizes !== undefined);

  // 仅在拖动结束时落盘，避免连续写入。
  const save = (pixels: number[]) => {
    const total = pixels.reduce((sum, value) => sum + value, 0);
    if (!total) return;
    const values = key === "designer" ? pixels : pixels.map(value => (value / total) * 100 + "%");
    const next = { ...useLayout.getState().sizes, [key]: values };
    useLayout.setState({ sizes: next });
    void setStoreValue(storageKey, next);
  };

  return { ready, sizes: sizes ?? [], save };
}
