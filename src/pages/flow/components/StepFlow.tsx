import { useThemeStore } from "../../../models/theme";
import {
  Background,
  Connection,
  Controls,
  Edge,
  Handle,
  MarkerType,
  NodeProps,
  EdgeChange,
  NodeChange,
  Position,
  ReactFlow,
  useReactFlow,
  useStore,
  addEdge,
  applyEdgeChanges,
  applyNodeChanges,
} from "@xyflow/react";
import { useCallback, useEffect, useMemo } from "react";

import { nodeType } from "..";
import { useIntl } from "react-intl";
import { useWorkflowStore } from "../../../models/workflow";

// 不需要下挂节点的步骤类型（串口/网口通信步骤）
const noSourceTypes = new Set(["SerialPortStep", "VirtualSerialPortStep", "SerialMonitorStep", "TcpClientStep", "TcpServerStep", "MqttClientStep", "MqttServerStep"]);

const StepNode = ({ type, data }: NodeProps<WorkflowNode>) => {
  const intl = useIntl();
  return (
    <div>
      <Handle type="target" position={Position.Top} />
      <div style={{ color: "var(--ant-color-text-secondary)", fontSize: 12, textAlign: "left" }}>
        {intl.formatMessage(nodeType[type as keyof typeof nodeType])}
      </div>
      <div style={{ fontSize: 14, fontWeight: 500 }}>{data.name}</div>
      {!noSourceTypes.has(type as string) && (
        <Handle type="source" position={Position.Bottom} />
      )}
    </div>
  );
};

export default () => {
  const { select, setSelect } = useWorkflowStore();
  const mode = useThemeStore(state => state.mode);
  const { fitView } = useReactFlow();
  const width = useStore(state => state.width);
  const height = useStore(state => state.height);

  // 窗口或分栏调整结束后重新适配画布，不改变节点坐标。
  useEffect(() => {
    if (!width || !height) return;
    const timer = window.setTimeout(() => void fitView(), 100);
    return () => window.clearTimeout(timer);
  }, [width, height, fitView, select.id]);

  // 删除节点和连线会连续触发回调，保留前一次更新。
  const onNodesChange = useCallback(
    (changes: NodeChange<WorkflowNode>[]) => {
      const current = useWorkflowStore.getState().select;
      setSelect({
        ...current,
        nodes: applyNodeChanges(changes, current.nodes) as WorkflowNode[],
      });
    },
    [setSelect],
  );

  // 删除节点和连线会连续触发回调，保留前一次更新。
  const onEdgesChange = useCallback(
    (changes: EdgeChange<Edge>[]) => {
      const current = useWorkflowStore.getState().select;
      setSelect({
        ...current,
        edges: applyEdgeChanges(changes, current.edges),
      });
    },
    [setSelect],
  );

  const onConnect = useCallback(
    (params: Connection) =>
      //连线要结束箭头
      setSelect({
        ...select,
        edges: addEdge(
          {
            ...params,
            markerEnd: {
              type: MarkerType.ArrowClosed,
            },
          },
          select.edges,
        ),
      }),
    [select, setSelect],
  );

  const nodeTypes = useMemo(
    () =>
      Object.fromEntries(
        Object.keys(nodeType).map((type) => [type, StepNode]),
      ) as Record<string, typeof StepNode>,
    [],
  );

  return (
    <ReactFlow
      nodes={select.nodes}
      edges={select.edges}
      nodeTypes={nodeTypes}
      onNodesChange={onNodesChange}
      onEdgesChange={onEdgesChange}
      onConnect={onConnect}
      deleteKeyCode={["Backspace", "Delete"]}
      fitView
      minZoom={0.05}
      colorMode={mode}
      defaultEdgeOptions={{
        markerEnd: {
          type: MarkerType.ArrowClosed,
        },
      }}
    >
      <Controls />
      <Background />
    </ReactFlow>
  );
};
