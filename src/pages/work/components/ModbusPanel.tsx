import { invoke } from "@tauri-apps/api/core";
import { App, Button, Empty, Flex, Input, InputNumber, Popover, Switch, Tag, Typography } from "antd";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { FormattedMessage } from "react-intl";
import { useWorkrunStore } from "../../../models/workrun";
import "./ModbusPanel.css";

type Register = {
  name: string;
  address?: number;
  function_code: number;
  data_type: string;
  default_value?: number | string | boolean;
};

// 工作台只编辑本次发送的值，不覆盖设计器的初始值。
export default function ModbusPanel({ node, workflowId }: { node: WorkflowNode; workflowId: string }) {
  const { message } = App.useApp();
  const running = useWorkrunStore(state => state.runningIds.includes(workflowId));
  const rows = node.data.registers as Register[];
  const master = node.data.mode === "master_rtu" || node.data.mode === "master_tcp";
  const tcp = node.data.mode === "master_tcp" || node.data.mode === "slave_tcp";
  const [values, setValues] = useState<Record<number, string>>({});
  const [pending, setPending] = useState<number>();
  const [frame, setFrame] = useState("");
  const [editing, setEditing] = useState<number>();
  const [draft, setDraft] = useState("");

  // 扫描回包只更新表格，保留弹层内正在编辑的草稿。
  useEffect(() => {
    setValues({});
    setEditing(undefined);
    setFrame("");
    if (!running || !master) return;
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
  }, [workflowId, node.id, running, master]);

  // 下发成功后再更新显示值，保留 64 位整数精度。
  const send = async (index: number, value: string) => {
    if (pending !== undefined) return;
    setPending(index);
    try {
      const bytes = await invoke<number[]>("write_modbus_register", {
        workflowId, stepId: node.id, index, value,
        target: {
          register: rows[index], mode: node.data.mode, slave_id: node.data.slave_id,
          endian: node.data.endian, word_order: node.data.word_order,
        },
      });
      setValues(previous => ({ ...previous, [index]: value }));
      setEditing(current => current === index ? undefined : current);
      setFrame(bytes.map(byte => byte.toString(16).padStart(2, "0")).join(" ").toUpperCase());
    } catch (error) {
      message.error(String(error));
    } finally {
      setPending(undefined);
    }
  };

  return (
    <section className="modbus-panel">
      <Flex align="center" gap={8} wrap>
        <Typography.Text ellipsis style={{ color: "#1677ff", fontSize: 13, flex: 1 }}>
          {node.data.name}
        </Typography.Text>
        <Flex align="center" gap={8} wrap style={{ marginLeft: "auto" }}>
          <Tag>
            {master
              ? tcp
                ? <FormattedMessage id="step.ModbusStep.mode.master_tcp" defaultMessage="主站 TCP/IP" />
                : <FormattedMessage id="step.ModbusStep.mode.master_rtu" defaultMessage="主站 RTU" />
              : tcp
                ? <FormattedMessage id="step.ModbusStep.mode.slave_tcp" defaultMessage="从站 TCP/IP" />
                : <FormattedMessage id="step.ModbusStep.mode.slave_rtu" defaultMessage="从站 RTU" />}
          </Tag>
          <Tag>
            <FormattedMessage id="step.ModbusStep.slave_id" defaultMessage="站号" /> {String(node.data.slave_id)}
          </Tag>
          {master && (
            <Tag>
              <FormattedMessage id="work.modbus.interval" defaultMessage="扫描周期 {ms} ms"
                values={{ ms: String(node.data.scan_interval_ms) }} />
            </Tag>
          )}
        </Flex>
      </Flex>
      <div style={{ overflow: "auto", flex: 1 }}>
        {!rows.length ? <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} /> : (
          <table>
            <thead><tr>
              <th><FormattedMessage id="step.ModbusStep.name" defaultMessage="名称" /></th>
              <th><FormattedMessage id="step.ModbusStep.address" defaultMessage="地址" /></th>
              <th><FormattedMessage id="work.modbus.code" defaultMessage="功能码" /></th>
              <th><FormattedMessage id="step.ModbusStep.data_type" defaultMessage="类型" /></th>
              <th><FormattedMessage id="step.ModbusStep.default_value" defaultMessage="值" /></th>
            </tr></thead>
            <tbody>{rows.map((row, index) => {
              const writable = master && [1, 3].includes(row.function_code);
              const value = values[index] ?? String(row.default_value ?? "");
              const disabled = !writable || !running || row.address == null || pending !== undefined;
              const label = row.name || String(row.address ?? row.data_type);
              const display = <Input size="small" readOnly value={value} placeholder="—"
                aria-label={label} style={{ cursor: disabled ? "default" : "pointer" }} />;
              return (
                <tr key={index}>
                  <td>{row.name || "—"}</td>
                  <td>{row.address ?? "—"}</td>
                  <td>{String(row.function_code).padStart(2, "0")}</td>
                  <td>{row.data_type}</td>
                  <td>
                    {row.data_type === "Coil" ? (
                      <Switch checkedChildren="true" unCheckedChildren="false" aria-label={label}
                        checked={value === "true" || value === "1"} disabled={disabled}
                        loading={pending === index} onChange={checked => send(index, String(checked))} />
                    ) : writable && running && row.address != null ? (
                      <Popover trigger="click" placement="topRight"
                        open={editing === index}
                        onOpenChange={open => {
                          if (pending !== undefined) return;
                          if (open && editing !== index) {
                            setDraft(value);
                            setEditing(index);
                          } else if (!open) {
                            setEditing(current => current === index ? undefined : current);
                          }
                        }}
                        content={
                          <Flex gap={8}>
                            <InputNumber<string> stringMode controls={false} aria-label={label}
                              style={{ width: 180 }} value={draft || null} disabled={disabled}
                              onChange={next => setDraft(next ?? "")}
                              onPressEnter={event => {
                                if (draft && !disabled && !event.repeat && !event.nativeEvent.isComposing)
                                  void send(index, draft);
                              }} />
                            <Button type="primary" loading={pending === index} disabled={!draft || disabled}
                              onClick={() => send(index, draft)}>
                              <FormattedMessage id="work.modbus.confirm" defaultMessage="确认" />
                            </Button>
                          </Flex>
                        }>
                        {display}
                      </Popover>
                    ) : display}
                  </td>
                </tr>
              );
            })}</tbody>
          </table>
        )}
      </div>
      <Flex align="center" gap={12} wrap>
        <Typography.Text type="secondary" style={{ fontSize: 12, overflowWrap: "anywhere" }}>
          {frame ? <span>TX · {frame}</span> : !master
            ? <FormattedMessage id="work.modbus.slave" defaultMessage="从站模式不主动发送写请求" />
            : running
              ? <FormattedMessage id="work.modbus.hint" defaultMessage="切换开关直接下发，点击数值修改并确认。02、04 只读。" />
              : <FormattedMessage id="work.modbus.stopped" defaultMessage="启动工作流后可下发写指令" />}
        </Typography.Text>
      </Flex>
    </section>
  );
}
