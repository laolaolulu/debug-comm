import ModbusPollPanel from "./ModbusPollPanel";
import { usePanelLayout } from '../../../models/panelLayout';
import { usePanelMode } from '../../../models/panelMode';
import { ClearOutlined } from "@ant-design/icons";
import {
  Button,
  Empty,
  Flex,
  Segmented,
  Space,
  Splitter,
  Typography,
} from "antd";
import dayjs from "dayjs";
import { memo, useEffect, useMemo, useRef } from "react";
import { FormattedMessage } from "react-intl";
import { useMsgStore, type MsgData } from "../../../models/msgstore";
import { useWorkflowStore } from "../../../models/workflow";

const textDecoder = new TextDecoder();

const bytesToHex = (bytes: Uint8Array) =>
  Array.from(bytes, (byte) =>
    byte.toString(16).padStart(2, "0").toUpperCase(),
  ).join(" ");

const toBytes = (value: Uint8Array | number[]) =>
  value instanceof Uint8Array ? value : new Uint8Array(value);

const getRelatedSendStepIds = (workflow: Workflow, outputStepId: string) => {
  const lowerStepIds = new Set(
    workflow.edges
      .filter((edge) => edge.source === outputStepId)
      .map((edge) => edge.target),
  );
  const nodeById = new Map(workflow.nodes.map((node) => [node.id, node]));

  return [
    ...new Set(
      workflow.edges
        .filter((edge) => lowerStepIds.has(edge.target))
        .map((edge) => edge.source)
        .filter((stepId) => nodeById.get(stepId)?.type === "DisInputStep"),
    ),
  ];
};

// 缓存窗口滚动时复用已有行，避免重复解码、格式化历史报文。
const keys = new WeakMap<MsgData, number>();
let nextKey = 0;
function messageKey(item: MsgData) {
  if (!keys.has(item)) keys.set(item, ++nextKey);
  return keys.get(item);
}

const LogRow = memo(function LogRow({ item, mode, isSend, name }: {
  item: MsgData;
  mode: string;
  isSend: boolean;
  name?: string;
}) {
  const msg = toBytes(item.msg);
  return (
    <div
      style={{
        borderBottom: "1px solid var(--ant-color-border-secondary)",
        padding: "7px 0",
        whiteSpace: "pre-wrap",
        wordBreak: "break-word",
        display: "flex",
        justifyContent: isSend ? "flex-end" : "flex-start",
      }}
    >
      <div
        style={{
          maxWidth: "78%",
          padding: "6px 8px",
          border: `1px solid ${isSend ? "var(--ant-color-warning-border)" : "var(--ant-color-info-border)"}`,
          borderRadius: 6,
          background: isSend ? "var(--ant-color-warning-bg)" : "var(--ant-color-info-bg)",
        }}
      >
        <Flex justify="space-between" gap={8} wrap="wrap">
          <Typography.Text type="secondary" style={{ fontSize: 11 }}>
            {dayjs(item.time).format("YYYY-MM-DD HH:mm:ss.SSS")}
          </Typography.Text>
          <Typography.Text type="secondary" style={{ fontSize: 11 }}>
            {name} {item.monitor && (
              <span>{item.monitor.port} {item.monitor.direction} · PID {item.monitor.pid}
                {!!(item.monitor.flags & 1) && " · TRUNCATED"}
                {!!(item.monitor.flags & 2) && " · OVERFLOW"}
                {!!item.monitor.status && " · status " + item.monitor.status}
              </span>
            )} · {msg.length} B
          </Typography.Text>
        </Flex>
        <div style={{ marginTop: 4 }}>
          {mode === "hex"
            ? bytesToHex(msg)
            : textDecoder.decode(msg)}
        </div>
      </div>
    </div>
  );
});

const OutputPanel = ({
  node,
  workflow,
}: {
  node: WorkflowNode;
  workflow: Workflow;
}) => {
  const listRef = useRef<HTMLDivElement | null>(null);
  const [mode, setMode] = usePanelMode(workflow.id, node.id);
  const msgdata = useMsgStore(state => state.msgdata[workflow.id]);
  const clearStep = useMsgStore(state => state.clearStep);

  const { items, sendStepIdSet, nodeNameById } = useMemo(() => {
    const sendStepIds = getRelatedSendStepIds(workflow, node.id);
    const sessionStepIdSet = new Set([node.id, ...sendStepIds]);
    const sendStepIdSet = new Set(sendStepIds);
    const nodeNameById = new Map(
      workflow.nodes.map((workflowNode) => [
        workflowNode.id,
        workflowNode.data.name || workflowNode.id,
      ]),
    );
    const items = [...sessionStepIdSet]
      .flatMap(id => msgdata?.[id] ?? [])
      .sort((a, b) => a.time - b.time);

    return { items, sendStepIdSet, nodeNameById };
  }, [msgdata, node.id, workflow]);

  const receiveCount = useMsgStore(
    (state) => state.msgcount[workflow.id]?.[node.id] ?? 0,
  );

  useEffect(() => {
    const frame = requestAnimationFrame(() => {
      const list = listRef.current;
      if (list) {
        list.scrollTop = list.scrollHeight;
      }
    });
    return () => cancelAnimationFrame(frame);
  }, [items[items.length - 1], mode]);

  if (!mode) return null;

  return (
    <div
      style={{
        height: "calc(100% - 20px)",
        display: "flex",
        flexDirection: "column",
        margin: 10,
        padding: "10px 12px",
        background: "var(--ant-color-bg-container)",
        border: "1px solid var(--ant-color-border)",
        borderRadius: 8,
        boxShadow: "0 1px 4px rgba(15, 23, 42, 0.04)",
        minHeight: 0,
      }}
    >
      <Flex justify="space-between" align="center" gap={8}>
        <Typography.Text
          ellipsis
          style={{ color: "var(--ant-color-primary)", fontSize: 13, maxWidth: 180 }}
        >
          {node.data.name}
        </Typography.Text>
        <Space>
          <Segmented
            value={mode}
            options={["utf-8", "hex"]}
            onChange={setMode}
          />
          <Button
            icon={<ClearOutlined />}
            disabled={receiveCount === 0}
            onClick={async () => {
              await clearStep(workflow.id, node.id);
            }}
          >
            <FormattedMessage
              id="work.output.clearWithCount"
              defaultMessage="清空 ({count})"
              values={{ count: receiveCount }}
            />
          </Button>
        </Space>
      </Flex>

      <div
        ref={listRef} //为了调整滚动条到最下面
        style={{
          flex: 1,
          minHeight: 0,
          overflow: "auto",
          marginTop: 10,
          paddingRight: 4,
          fontFamily:
            "ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace",
          fontSize: 12,
        }}
      >
        {items.length === 0 ? (
          <Empty />
        ) : (
          items.map(item => (
            <LogRow key={messageKey(item)} item={item} mode={mode}
              isSend={item.monitor ? item.monitor.direction === "TX" : sendStepIdSet.has(item.stepBy)} name={nodeNameById.get(item.stepBy)} />
          ))
        )}
      </div>
    </div>
  );
};

export default () => {
  const select = useWorkflowStore((state) => state.select);
  // Modbus 面板靠前，其余按工作流节点顺序
  const nodes = select.nodes
    .filter((node) => ["DisOutputStep", "JavaScriptStep", "ModbusPollStep"].includes(node.type ?? ""))
    .sort((a, b) => Number(b.type === "ModbusPollStep") - Number(a.type === "ModbusPollStep"));
  // 按工作流和节点顺序恢复各窗口的宽度。
  const layoutKey = JSON.stringify([select.id, 'Output', ...nodes.map(node => node.id)]);
  const { sizes, save } = usePanelLayout(layoutKey);

  return nodes.length === 0 ? (
    <Empty />
  ) : (
    <Splitter key={layoutKey} onResizeEnd={save} style={{ height: "100%" }}>
      {nodes.map((node, index) => (
        <Splitter.Panel key={node.id} defaultSize={sizes[index]}>
          {node.type === "ModbusPollStep" ? (
            <ModbusPollPanel node={node} workflowId={select.id} />
          ) : (
            <OutputPanel node={node} workflow={select} />
          )}
        </Splitter.Panel>
      ))}
    </Splitter>
  );
};
