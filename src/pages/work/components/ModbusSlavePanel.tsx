import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import { FormattedMessage } from "react-intl";
import { useWorkrunStore } from "../../../models/workrun";
import ModbusRegisters, { type ModbusPanelProps, type Register } from "./ModbusRegisters";
import { App, Tag } from "antd";

// 从站同步本站寄存器，编辑仅更新运行中的地址空间。
export default function ModbusSlavePanel({ node, workflowId }: ModbusPanelProps) {
  const { message } = App.useApp();
  const running = useWorkrunStore(state => state.runningIds.includes(workflowId));
  const rows = node.data.registers as Register[];
  const tcp = node.data.mode === "tcp";
  const [values, setValues] = useState<Record<number, string>>({});

  const slaveValues = useCallback((edit?: [number, string]) =>
    invoke<Record<number, string>>("modbus_slave_values", {
      workflowId, stepId: node.id, edit,
      target: {
        registers: rows, mode: node.data.mode, slave_id: node.data.slave_id,
        endian: node.data.endian, word_order: node.data.word_order,
      },
    }), [workflowId, node.id, rows, node.data.mode, node.data.slave_id, node.data.endian, node.data.word_order]);

  useEffect(() => {
    setValues({});
    if (!running) return;
    let active = true;
    const updates = listen<{
      workflowId: string; stepId: string; values: Record<number, string>;
    }>("modbus-slave-values", ({ payload }) => {
      if (active && payload.workflowId === workflowId && payload.stepId === node.id) {
        setValues(payload.values);
      }
    });
    void updates.then(() => slaveValues()).then(snapshot => {
      if (active) setValues(previous => ({ ...snapshot, ...previous }));
    }).catch(error => {
      if (active) message.error(String(error));
    });
    return () => {
      active = false;
      void updates.then(unlisten => unlisten());
    };
  }, [workflowId, node.id, running, slaveValues, message]);

  return (
    <ModbusRegisters key={JSON.stringify([workflowId, node.id, running])} node={node} running={running} values={values}
      canEdit={() => true} onEdit={async (index, value) => setValues(await slaveValues([index, value]))}
      tags={<>
        <Tag>{tcp
          ? <FormattedMessage id="step.modbus.mode.slave_tcp" defaultMessage="从站 TCP/IP" />
          : <FormattedMessage id="step.modbus.mode.slave_rtu" defaultMessage="从站 RTU" />}</Tag>
        <Tag><FormattedMessage id="step.modbus.local" defaultMessage="本站站号" /> {String(node.data.slave_id)}</Tag>
      </>}
      status={<FormattedMessage id="work.modbus.slave" defaultMessage="修改从站当前值，主站下次读取时生效。" />}
    />
  );
}
