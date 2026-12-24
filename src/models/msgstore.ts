import { listen } from "@tauri-apps/api/event";
import Dexie, { type Table } from "dexie";
import { create } from "zustand";

const DB_NAME = "debug-com-msg";
const RECENT_LIMIT = 100;

export type MsgData = {
  taskId: string;
  stepId: string;
  stepBy: string;
  monitor?: { port: string; direction: "TX" | "RX"; pid: number; flags: number; status: number };
  msg: Uint8Array;
  time: number;
};

type RawMsgData = Omit<MsgData, "msg"> & {
  msg: Uint8Array | number[];
};

const normalizeMessage = (record: RawMsgData): MsgData => ({
  ...record,
  msg: record.msg instanceof Uint8Array ? record.msg : new Uint8Array(record.msg),
});

class MsgDatabase extends Dexie {
  msgdata!: Table<
    MsgData & {
      id?: number;
    },
    number
  >;

  constructor() {
    super(DB_NAME);

    // `++` 使用 autoIncrement 主键，MsgData 不需要暴露业务 id。
    this.version(1).stores({
      msgdata: "++,by_task_step_time,[taskId+stepId+time]",
    });
    // 移除未使用的无效索引字段 by_task_step_time。
    this.version(2).stores({
      msgdata: "++,[taskId+stepId+time]",
    });
  }
}

type MsgState = {
  /** 当前加载到前端内存里的消息列表，界面按 taskId/stepId 自己筛选。 */
  msgdata: Record<string, Record<string, MsgData[]>>;
  /** IndexedDB 中每个 taskId + stepId 的消息总数，用于清空按钮计数。*/
  msgcount: Record<string, Record<string, number>>;
  /** 统一写入入口：写 IndexedDB 后同步追加到内存 state。*/
  appendMessage: (record: RawMsgData) => Promise<void>;
  /** 清空单个 step 的消息。*/
  clearStep: (taskId: string, stepId: string) => Promise<void>;
};

const db = new MsgDatabase();

const index = "[taskId+stepId+time]";
const stepLogs = (taskId: string, stepId: string) => db.msgdata.where(index)
  .between([taskId, stepId, Dexie.minKey], [taskId, stepId, Dexie.maxKey]);

// 按索引跳到下一组，只读取每个节点最近的日志正文。
const readLatestMessagesGroupByStep = () => db.transaction("r", db.msgdata, async () => {
  const msgdata: MsgState["msgdata"] = {};
  const msgcount: MsgState["msgcount"] = {};
  let first = await db.msgdata.orderBy(index).first();
  while (first) {
    const { taskId, stepId } = first;
    const recent = await stepLogs(taskId, stepId).reverse().limit(RECENT_LIMIT).toArray();
    (msgdata[taskId] ??= {})[stepId] = recent.reverse().map(normalizeMessage);
    (msgcount[taskId] ??= {})[stepId] = await stepLogs(taskId, stepId).count();
    first = await db.msgdata.where(index).above([taskId, stepId, Dexie.maxKey]).first();
  }
  return { msgdata, msgcount };
});

export const useMsgStore = create<MsgState>((set) => ({
  msgdata: {},
  msgcount: {},
  appendMessage: async (record) => {
    await ready;
    const message = normalizeMessage(record);
    await db.msgdata.add(message);
    set((state) => ({
      msgdata: {
        ...state.msgdata,
        [message.taskId]: {
          ...state.msgdata[message.taskId],
          [message.stepId]: [...(state.msgdata[message.taskId]?.[message.stepId] ?? []), message]
            .sort((a, b) => a.time - b.time).slice(-RECENT_LIMIT),
        },
      },
      msgcount: {
        ...state.msgcount,
        [message.taskId]: {
          ...(state.msgcount[message.taskId] ?? {}),
          [message.stepId]: (state.msgcount[message.taskId]?.[message.stepId] ?? 0) + 1,
        },
      },
    }));
  },

  clearStep: async (taskId, stepId) => {
    await ready;
    await stepLogs(taskId, stepId).delete();
    set((state) => ({
      msgdata: {
        ...state.msgdata,
        [taskId]: { ...state.msgdata[taskId], [stepId]: [] },
      },
      msgcount: {
        ...state.msgcount,
        [taskId]: {
          ...(state.msgcount[taskId] ?? {}),
          [stepId]: 0,
        },
      },
    }));
  },
}));

// 恢复完成前到达的消息等待快照，避免覆盖刚收到的日志。
const ready = readLatestMessagesGroupByStep().then(snapshot => useMsgStore.setState(snapshot));
const subscription = listen<RawMsgData>("workflow-step-message", ({ payload }) => {
  void useMsgStore.getState().appendMessage(payload);
});
if (import.meta.hot) {
  import.meta.hot.dispose(() => { void subscription.then(unlisten => unlisten()); });
}
