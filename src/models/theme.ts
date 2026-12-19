import { create } from "zustand";
import { getStoreValue, setStoreValue } from "../appStore";

type Mode = "light" | "dark";

export const useThemeStore = create<{
  mode: Mode;
  toggle: () => void;
}>((set, get) => ({
  mode: "dark",
  toggle: () => {
    const mode = get().mode === "dark" ? "light" : "dark";
    set({ mode });
    void setStoreValue("theme", mode);
  },
}));

const initial = useThemeStore.getState();
void getStoreValue<Mode>("theme", initial.mode).then((mode) => {
  if (useThemeStore.getState() === initial && (mode === "light" || mode === "dark")) {
    useThemeStore.setState({ mode });
  }
});
