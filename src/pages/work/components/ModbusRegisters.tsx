import { App, Button, Empty, Flex, Input, InputNumber, Popover, Switch, Typography } from "antd";
import { useRef, useState, type ReactNode } from "react";
import { FormattedMessage } from "react-intl";
import "./ModbusRegisters.css";

export type ModbusPanelProps = { node: WorkflowNode; workflowId: string };
export type Register = {
  name: string;
  address?: number;
  function_code: number;
  data_type: string;
  default_value?: number | string | boolean;
};

type Props = {
  node: WorkflowNode;
  running: boolean;
  values: Record<number, string>;
  tags: ReactNode;
  status: ReactNode;
  canEdit: (row: Register) => boolean;
  onEdit: (index: number, value: string) => Promise<void>;
};

// 共用编辑控件，外部数据刷新时保留正在编辑的草稿。
export default function ModbusRegisters({ node, running, values, tags, status, canEdit, onEdit }: Props) {
  const { message } = App.useApp();
  const rows = node.data.registers as Register[];
  const [pending, setPending] = useState<number>();
  const [editing, setEditing] = useState<number>();
  const [draft, setDraft] = useState("");
  const headRef = useRef<HTMLDivElement>(null);
  const send = async (index: number, value: string) => {
    if (pending !== undefined) return;
    setPending(index);
    try {
      await onEdit(index, value);
      setEditing(current => current === index ? undefined : current);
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
          {tags}
        </Flex>
      </Flex>
      <div className="modbus-table-scroll">
        {!rows.length ? <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} /> : (
          <>
            <div className="modbus-table-head" ref={headRef}>
              <table>
                <thead>
                  <tr>
                    <th><FormattedMessage id="step.modbus.name" defaultMessage="名称" /></th>
                    <th><FormattedMessage id="step.modbus.address" defaultMessage="地址" /></th>
                    <th><FormattedMessage id="work.modbus.code" defaultMessage="功能码" /></th>
                    <th><FormattedMessage id="step.modbus.data_type" defaultMessage="类型" /></th>
                    <th><FormattedMessage id="step.modbus.default_value" defaultMessage="值" /></th>
                  </tr>
                </thead>
              </table>
            </div>
            <div className="modbus-table-body" onScroll={event => {
              if (headRef.current) headRef.current.scrollLeft = event.currentTarget.scrollLeft;
            }}>
              <table>
                <tbody>
                  {rows.map((row, index) => {
                    const writable = canEdit(row);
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
                  })}
                </tbody>
              </table>
            </div>
          </>
        )}
      </div>
      {running && (
        <Flex align="center" gap={12} wrap>
          <Typography.Text type="secondary" style={{ fontSize: 12, overflowWrap: "anywhere" }}>
            {status}
          </Typography.Text>
        </Flex>
      )}
    </section>
  );
}

