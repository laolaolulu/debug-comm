import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { FormattedMessage } from "react-intl";
import { useWorkrunStore } from "../../../models/workrun";
import ModbusRegisters, { type ModbusPanelProps, type Register } from "./ModbusRegisters";
import { Tag } from "antd";

// 主站接收轮询值，手动编辑时向下挂通信口发送写请求。
export default function ModbusPollPanel({ node, workflowId }: ModbusPanelProps) {
  const running = useWorkrunStore(state => state.runningIds.includes(workflowId));
  const rows = node.data.registers as Register[];
  const tcp = node.data.mode === "tcp";
  const [values, setValues] = useState<Record<number, string>>({});
  const [frame, setFrame] = useState("");

  useEffect(() => {
    setValues({});
    setFrame("");
    if (!running) return;
    let active = true;
    const subscription = listen<{
      workflowId: string; stepId: string; index: number; value: string;
    }>("modbus-register-value", ({ payload }) => {
      if (!active || payload.workflowId !== workflowId || payload.stepId !== node.id) return;
      setValues(previous => previous[payload.index] === payload.value
        ? previous : { ...previous, [payload.index]: payload.value });
    });
    return () => {
      active = false;
      void subscription.then(unlisten => unlisten());
    };
  }, [workflowId, node.id, running]);

  const write = async (index: number, value: string) => {
    const bytes = await invoke<number[]>("write_modbus_register", {
      workflowId, stepId: node.id, index, value,
      target: {
        register: rows[index], mode: node.data.mode, slave_id: node.data.slave_id,
        endian: node.data.endian, word_order: node.data.word_order,
      },
    });
    setValues(previous => ({ ...previous, [index]: value }));
    setFrame(bytes.map(byte => byte.toString(16).padStart(2, "0")).join(" ").toUpperCase());
  };

  return (
    <ModbusRegisters key={JSON.stringify([workflowId, node.id, running])} node={node} running={running} values={values}
      canEdit={row => [1, 3].includes(row.function_code)} onEdit={write}
      tags={<>
        <Tag>{tcp
          ? <FormattedMessage id="step.modbus.mode.master_tcp" defaultMessage="主站 TCP/IP" />
          : <FormattedMessage id="step.modbus.mode.master_rtu" defaultMessage="主站 RTU" />}</Tag>
        <Tag><FormattedMessage id="step.modbus.target" defaultMessage="目标站号" /> {String(node.data.slave_id)}</Tag>
        <Tag><FormattedMessage id="work.modbus.interval" defaultMessage="扫描周期 {ms} ms"
          values={{ ms: String(node.data.scan_interval_ms) }} /></Tag>
      </>}
      status={frame ? <span>TX · {frame}</span> :
        <FormattedMessage id="work.modbus.hint" defaultMessage="切换开关直接下发，点击数值修改并确认。02、04 只读。" />}
    />
  );
}
